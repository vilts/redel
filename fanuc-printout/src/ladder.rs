//! The LADDER DIAGRAM section: nets with their step numbers, contacts,
//! coils and functional-instruction boxes.
//!
//! The drawing is a character grid. Each net starts with `Nnnnnn|` in the
//! margin. Each logic row is a line with a row letter, the step number on
//! the first row of the net, and the graphics:
//!
//! ```text
//!  N00001| START   STOP                                        RUN  |
//!  A    1*---||----|/|--*--------------------------------------()--*
//!        |X10.0   X10.1  |                                     Y2.0  |
//!        |                                                           | 00002
//!        |  RUN          |                                           |
//!  B     *---||----------*                                           |
//!        | Y2.0                                                      |
//! ```
//!
//! Symbols are on the line above a graphic, addresses on the line below.
//! Functional instructions are boxes: `*SUBnn |param` on the first row, the
//! name on the line below, one more parameter per row, a `.---.` border
//! below.
//!
//! This parser does not rebuild the connection topology; it extracts what
//! each net contains, which is enough to check a decoder net by net.

use redel_core::Address;

use crate::{Error, Printout};

/// Section title as printed.
pub const SECTION: &str = "LADDER DIAGRAM";

/// Kind of a drawn element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CellKind {
    /// `-||-`
    Contact,
    /// `-|/|-`
    NegatedContact,
    /// `-()-`
    Coil,
}

/// One drawn contact or coil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub kind: CellKind,
    pub address: Address,
    /// 1-based line number of the row line.
    pub line: usize,
}

/// One functional-instruction box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionBox {
    pub number: u16,
    pub name: String,
    /// Parameters exactly as printed, top to bottom.
    pub params: Vec<String>,
    pub line: usize,
}

/// One net of the ladder diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LadderNet {
    pub number: u32,
    /// Step number printed on the first row.
    pub first_step: u32,
    /// 1-based line number of the `Nnnnnn|` line.
    pub line: usize,
    /// Number of drawn rows (row-letter lines).
    pub rows: u32,
    pub cells: Vec<Cell>,
    pub functions: Vec<FunctionBox>,
}

/// Parse every net of the LADDER DIAGRAM section.
pub fn parse(printout: &Printout) -> Result<Vec<LadderNet>, Error> {
    // Collect each net's lines; nets may continue across a page break.
    // Printouts differ in left margin, so lines are re-indented to put the
    // net number at column 1, the layout the column rules below assume.
    struct NetLines {
        number: u32,
        line: usize,
        margin: usize,
        lines: Vec<(usize, String)>,
    }

    let mut groups: Vec<NetLines> = Vec::new();
    for page in printout.section(SECTION) {
        for (line_no, line) in &page.lines {
            if let Some((number, margin)) = net_header(line) {
                groups.push(NetLines {
                    number,
                    line: *line_no,
                    margin,
                    lines: Vec::new(),
                });
            }
            if line.contains("NET No.") {
                continue;
            }
            if let Some(g) = groups.last_mut() {
                let indent = line.len() - line.trim_start_matches(' ').len();
                let text = format!(" {}", &line[indent.min(g.margin)..]);
                g.lines.push((*line_no, text));
            }
        }
    }
    groups
        .into_iter()
        .map(|g| {
            let lines: Vec<(usize, &str)> = g.lines.iter().map(|(n, l)| (*n, l.as_str())).collect();
            parse_net(g.number, g.line, &lines)
        })
        .collect()
}

/// `N00001|` after any margin → (1, margin width).
fn net_header(line: &str) -> Option<(u32, usize)> {
    let t = line.trim_start_matches(' ');
    let digits = t.strip_prefix('N')?.get(..5)?;
    if t.as_bytes().get(6) != Some(&b'|') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, line.len() - t.len()))
}

/// A row line has a row letter at column 1, an optional step number in
/// columns 3–6 and a rail character at column 7. Returns the step, if any.
fn row_line(line: &str) -> Option<Option<u32>> {
    let b = line.as_bytes();
    if b.len() < 8 || b[0] != b' ' || !b[1].is_ascii_uppercase() || b[2].is_ascii_digit() {
        return None;
    }
    if !(b[2] == b' ' || b[2].is_ascii_uppercase()) || !matches!(b[7], b'*' | b'|') {
        return None;
    }
    let step = line[3..7].trim();
    if step.is_empty() {
        Some(None)
    } else {
        step.parse().ok().map(Some)
    }
}

fn parse_net(number: u32, line: usize, lines: &[(usize, &str)]) -> Result<LadderNet, Error> {
    let mut first_step = None;
    let mut rows = 0;
    let mut cells = Vec::new();
    let mut functions = Vec::new();

    for (i, &(line_no, text)) in lines.iter().enumerate() {
        let Some(step) = row_line(text) else {
            continue;
        };
        rows += 1;
        if first_step.is_none() {
            first_step = step;
        }

        let graphics = find_graphics(text);
        if !graphics.is_empty() {
            let (_, below) = lines.get(i + 1).copied().unwrap_or((line_no, ""));
            let addresses = find_addresses(below);
            if addresses.len() != graphics.len() {
                return Err(Error::syntax(
                    line_no,
                    format!(
                        "net {number}: {} graphics but {} addresses below them",
                        graphics.len(),
                        addresses.len()
                    ),
                ));
            }
            for (kind, text) in graphics.into_iter().zip(addresses) {
                let address = text.parse().map_err(|e| {
                    Error::syntax(line_no + 1, format!("bad address {text:?}: {e}"))
                })?;
                cells.push(Cell {
                    kind,
                    address,
                    line: line_no,
                });
            }
        }

        if let Some(b) = parse_box(text, &lines[i..])? {
            functions.push(b);
        }
    }

    let first_step = first_step
        .ok_or_else(|| Error::syntax(line, format!("net {number}: no step number found")))?;
    Ok(LadderNet {
        number,
        first_step,
        line,
        rows,
        cells,
        functions,
    })
}

/// Graphics on a row line, left to right.
fn find_graphics(line: &str) -> Vec<CellKind> {
    const PATTERNS: [(&str, CellKind); 3] = [
        ("-||-", CellKind::Contact),
        ("-|/|-", CellKind::NegatedContact),
        ("-()-", CellKind::Coil),
    ];
    let mut found: Vec<(usize, CellKind)> = PATTERNS
        .iter()
        .flat_map(|(p, kind)| line.match_indices(p).map(move |(i, _)| (i, *kind)))
        .collect();
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, k)| k).collect()
}

/// Address tokens on an address line, left to right. Neighbouring
/// addresses may touch (`R535.5F1000.6`). A token must start at the start
/// of a word or right after a digit, so box names such as `END1` are skipped.
fn find_addresses(line: &str) -> Vec<&str> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let starts_word = i == 0 || !b[i - 1].is_ascii_alphabetic();
        if b[i].is_ascii_uppercase() && starts_word && b.get(i + 1).is_some_and(u8::is_ascii_digit)
        {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if b.get(j) == Some(&b'.') && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
                j += 2;
            }
            out.push(&line[i..j]);
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// A functional-instruction box starting on this row line, if any.
/// `lines[0]` is the row line; following lines hold the name and rows.
fn parse_box(text: &str, lines: &[(usize, &str)]) -> Result<Option<FunctionBox>, Error> {
    let Some(start) = text.find("*SUB") else {
        return Ok(None);
    };
    let line_no = lines[0].0;
    let after = &text[start + 4..];
    let digits_start = after.len() - after.trim_start().len();
    let digits: String = after[digits_start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let number: u16 = digits
        .parse()
        .map_err(|_| Error::syntax(line_no, "SUB box without a number"))?;

    // Column after the number: '|' opens a parameter column, '*' closes the box.
    let rest_start = start + 4 + digits_start + digits.len();
    let border = text[rest_start..]
        .find(['|', '*'])
        .map(|i| rest_start + i)
        .ok_or_else(|| Error::syntax(line_no, "unterminated SUB box"))?;

    let name_line = lines.get(1).map_or("", |l| l.1);
    let name = column(name_line, start + 1, border).to_string();

    let mut params = Vec::new();
    if text.as_bytes()[border] == b'|' {
        let right = text[border + 1..]
            .find(['|', '*'])
            .map(|i| border + 1 + i)
            .ok_or_else(|| Error::syntax(line_no, "SUB box without a right border"))?;
        params.push(column(text, border + 1, right).to_string());
        for &(_, l) in &lines[1..] {
            if l.as_bytes().get(border) == Some(&b'.') {
                break;
            }
            if row_line(l).is_some() {
                params.push(column(l, border + 1, right).to_string());
            }
        }
        while params.last().is_some_and(String::is_empty) {
            params.pop();
        }
    }
    Ok(Some(FunctionBox {
        number,
        name,
        params,
        line: line_no,
    }))
}

/// Trimmed text in byte columns `start..end` (printouts are ASCII).
fn column(line: &str, start: usize, end: usize) -> &str {
    let end = end.min(line.len());
    line.get(start.min(end)..end).unwrap_or("").trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic nets in the printout's layout (not real machine data).
    const SAMPLE: &str = "\
[SHOP]

              ***     LADDER DIAGRAM     ***                     PAGE   1
                                          NET No.
 N00001| START   STOP                                             RUN  |
 A    1*---||----|/|--*--------------------------------------------()--*
       |X10.0   X10.1 |                                          Y2.0  |
       |              |                                                | 00002
       |  RUN         |                                                |
 B     *---||---------*                                                |
       | Y2.0                                                          |
       |  00001                                                        |
 N00002| RUN    ACT   .------.-----------.                        DONE |
 C    5*---||---------*SUB36 |0001       *-------------------------()--*
       | Y2.0         |ADDB  |           |                       R0.3  |
       |  00001       |      |           |                             |
       |  RUN2  ACT2  |      |           |                             |
 D     *---||--||-----*      |D100       |                             |
       |R535.5F1000.6 |      |           |                             |
       |              |      |           |                             |
 E     |              |      |-0000000010|                             |
       |              |      |           |                             |
 F     |              |      |D100       |                             |
       |              .------.-----------.                             |
[SHOP]

              ***     LADDER DIAGRAM     ***                     PAGE   2
                                          NET No.
 N00003|       .------.                                                |
 A   13*-------*SUB 1 *------------------------------------------------*
       |       |END1  |                                                |
       |       .------.                                                |
";

    fn sample() -> Vec<LadderNet> {
        parse(&Printout::from_text(SAMPLE)).unwrap()
    }

    fn cells(net: &LadderNet) -> Vec<String> {
        net.cells
            .iter()
            .map(|c| format!("{:?} {}", c.kind, c.address))
            .collect()
    }

    #[test]
    fn nets_and_first_steps() {
        let nets = sample();
        let shape: Vec<(u32, u32, u32)> = nets
            .iter()
            .map(|n| (n.number, n.first_step, n.rows))
            .collect();
        assert_eq!(shape, [(1, 1, 2), (2, 5, 4), (3, 13, 1)]);
    }

    #[test]
    fn contacts_and_coils() {
        let nets = sample();
        assert_eq!(
            cells(&nets[0]),
            [
                "Contact X10.0",
                "NegatedContact X10.1",
                "Coil Y2.0",
                "Contact Y2.0"
            ]
        );
        // Touching addresses are split.
        assert_eq!(
            cells(&nets[1]),
            [
                "Contact Y2.0",
                "Coil R0.3",
                "Contact R535.5",
                "Contact F1000.6"
            ]
        );
    }

    #[test]
    fn function_boxes() {
        let nets = sample();
        let b = &nets[1].functions[0];
        assert_eq!((b.number, b.name.as_str()), (36, "ADDB"));
        assert_eq!(b.params, ["0001", "D100", "-0000000010", "D100"]);

        let end = &nets[2].functions[0];
        assert_eq!((end.number, end.name.as_str()), (1, "END1"));
        assert!(end.params.is_empty());
        assert!(nets[2].cells.is_empty(), "END1 name must not read as D1");
    }

    #[test]
    fn graphic_and_address_counts_must_match() {
        let text = "***  LADDER DIAGRAM  ***  PAGE 1\n N00001|\n A    1*---||----||--*\n       |X10.0         |\n";
        let err = parse(&Printout::from_text(text)).unwrap_err();
        assert!(matches!(err, Error::Syntax { line: 3, .. }), "{err}");
    }
}
