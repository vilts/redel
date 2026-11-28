//! The SYMBOL & COMMENT section.
//!
//! Each entry line has a running number, an address, a symbol and an
//! optional comment in fixed columns:
//!
//! ```text
//! NO.    ADDRESS      SYMBOL                   COMMENT
//!
//! 0001   X0051.0      LAMP1          PANEL LAMP 1
//! 0002   R0190        DATA0
//! ```
//!
//! The `ADDRESS` and `SYMBOL` columns start under their header words.
//! Comments start [`COMMENT_OFFSET`] characters after the symbol column,
//! not under the `COMMENT` header word.

use redel_core::{Address, Symbol};

use crate::{Error, Printout};

/// Section title as printed.
pub const SECTION: &str = "SYMBOL & COMMENT";

/// Comment column, counted from the start of the symbol column.
///
/// Measured on a PMC-RB2 printout: symbols at column 21, comments at column
/// 36 (1-based), for every entry that has a comment.
pub const COMMENT_OFFSET: usize = 15;

/// One numbered entry of the symbol listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolEntry {
    /// Running number printed in the `NO.` column.
    pub number: u32,
    /// 1-based line number in the printout.
    pub line: usize,
    pub symbol: Symbol,
}

/// Parse every entry of the SYMBOL & COMMENT section, in printed order.
///
/// Returns an empty list if the printout has no such section.
pub fn parse(printout: &Printout) -> Result<Vec<SymbolEntry>, Error> {
    let mut entries = Vec::new();
    let mut columns: Option<Columns> = None;

    for page in printout.section(SECTION) {
        // Pages repeat the column header; fall back to the previous one if missing.
        if let Some(c) = page.lines.iter().find_map(|(_, l)| Columns::from_header(l)) {
            columns = Some(c);
        }
        let cols = columns.ok_or_else(|| Error::MissingHeader {
            section: SECTION.to_string(),
            page: page.number,
        })?;

        for (line_no, line) in &page.lines {
            if let Some(entry) = parse_entry(*line_no, line, cols)? {
                entries.push(entry);
            }
        }
    }
    Ok(entries)
}

#[derive(Debug, Clone, Copy)]
struct Columns {
    address: usize,
    symbol: usize,
}

impl Columns {
    fn from_header(line: &str) -> Option<Self> {
        if !line.trim_start().starts_with("NO.") {
            return None;
        }
        Some(Self {
            address: line.find("ADDRESS")?,
            symbol: line.find("SYMBOL")?,
        })
    }
}

/// Parse one body line. Returns `None` for lines that are not entries.
fn parse_entry(line_no: usize, line: &str, cols: Columns) -> Result<Option<SymbolEntry>, Error> {
    let first = line.split_whitespace().next().unwrap_or("");
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    let number = first
        .parse()
        .map_err(|_| Error::syntax(line_no, "entry number too large"))?;

    let address_text = field(line, cols.address, cols.symbol);
    let address: Address = address_text
        .parse()
        .map_err(|e| Error::syntax(line_no, format!("bad address {address_text:?}: {e}")))?;

    let comment_col = cols.symbol + COMMENT_OFFSET;
    let name = field(line, cols.symbol, comment_col).to_string();
    let comment = field(line, comment_col, usize::MAX).to_string();

    Ok(Some(SymbolEntry {
        number,
        line: line_no,
        symbol: Symbol {
            address,
            name,
            comment,
        },
    }))
}

/// Trimmed text of `line` in character columns `start..end` (0-based).
fn field(line: &str, start: usize, end: usize) -> &str {
    let byte_at = |col: usize| line.char_indices().nth(col).map_or(line.len(), |(i, _)| i);
    let (s, e) = (byte_at(start), byte_at(end));
    line[s..e.max(s)].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic listing in the printout's layout (not real machine data).
    const SAMPLE: &str = "\
[SHOP]

              ***     SYMBOL & COMMENT     ****                  PAGE   1
NO.    ADDRESS      SYMBOL                   COMMENT

0001   X0010.0      START          CYCLE START BUTTON
0002   X0010.1      *STOP
0003   Y0020.7      LAMP.1         LAMP 1 (FRONT)
[SHOP]

              ***     SYMBOL & COMMENT     ****                  PAGE   2
NO.    ADDRESS      SYMBOL                   COMMENT

0004   R0100        WORD1
0005   R0101                       COMMENT ONLY
[SHOP]

              ***     LADDER DIAGRAM     ***                     PAGE   1
0006   X0000.0      NOTME
";

    fn sample() -> Vec<SymbolEntry> {
        parse(&Printout::from_text(SAMPLE)).unwrap()
    }

    #[test]
    fn reads_all_entries_across_pages_only_in_section() {
        let e = sample();
        let numbers: Vec<u32> = e.iter().map(|e| e.number).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5]);
        assert_eq!(e[0].line, 6);
    }

    #[test]
    fn splits_columns() {
        let e = sample();
        let s = &e[0].symbol;
        assert_eq!(s.address.to_string(), "X10.0");
        assert_eq!(s.name, "START");
        assert_eq!(s.comment, "CYCLE START BUTTON");

        assert_eq!(e[1].symbol.name, "*STOP");
        assert_eq!(e[1].symbol.comment, "");
        assert_eq!(e[2].symbol.comment, "LAMP 1 (FRONT)");
    }

    #[test]
    fn byte_addresses_and_comment_only_entries() {
        let e = sample();
        assert_eq!(e[3].symbol.address.to_string(), "R100");
        assert_eq!(e[3].symbol.address.bit, None);
        assert_eq!(e[4].symbol.name, "");
        assert_eq!(e[4].symbol.comment, "COMMENT ONLY");
    }

    #[test]
    fn reports_bad_address_with_line_number() {
        let text = "***  SYMBOL & COMMENT  ****  PAGE 1\n\
                    NO.    ADDRESS      SYMBOL\n\
                    0001   X00?0.0      BAD\n";
        let err = parse(&Printout::from_text(text)).unwrap_err();
        assert!(matches!(err, Error::Syntax { line: 3, .. }), "{err}");
    }

    #[test]
    fn missing_header_is_an_error() {
        let text = "***  SYMBOL & COMMENT  ****  PAGE 1\n0001   X0000.0      A\n";
        let err = parse(&Printout::from_text(text)).unwrap_err();
        assert_eq!(
            err,
            Error::MissingHeader {
                section: SECTION.into(),
                page: 1
            }
        );
    }

    #[test]
    fn no_section_gives_empty_list() {
        assert!(parse(&Printout::from_text("hello\n")).unwrap().is_empty());
    }
}
