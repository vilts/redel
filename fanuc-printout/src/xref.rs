//! The CROSS REFERENCE section.
//!
//! One entry per address or numbered function, followed by the nets that
//! use it:
//!
//! ```text
//!   ADDRESS     SYMBOL   COMMENT
//!
//! X0010.0       START    CYCLE START BUTTON
//! -||- -|/|- :  N.00052  N.00054  N.00056  N.00058  N.00059  N.00060  N.00061
//!               N.00064
//! -()- -(/)- :  N.00003
//!
//! R0190         DATA0
//!               N.00039  N.00040
//!
//! TMR   No.1
//!               N.00421
//! ```
//!
//! Bit addresses list contact uses (`-||- -|/|- :`) and coil uses
//! (`-()- -(/)- :`) separately; byte addresses and functions list nets only.
//! Lines starting with spaces continue the list above them.

use redel_core::Address;

use crate::{Error, Printout};

/// Section title as printed.
pub const SECTION: &str = "CROSS REFERENCE";

const CONTACT_PREFIX: &str = "-||- -|/|- :";
const COIL_PREFIX: &str = "-()- -(/)- :";

/// What an entry refers to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum XrefKey {
    Address(Address),
    /// A numbered functional instruction, e.g. `TMR No.1`.
    Function {
        name: String,
        number: u32,
    },
}

/// One cross-reference entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XrefEntry {
    pub key: XrefKey,
    pub symbol: String,
    pub comment: String,
    /// 1-based line number of the entry heading.
    pub line: usize,
    /// Nets using the address as a contact (`-||-`, `-|/|-`).
    pub contacts: Vec<u32>,
    /// Nets using the address as a coil (`-()-`, `-(/)-`).
    pub coils: Vec<u32>,
    /// Nets listed without a use kind (byte addresses, functions).
    pub nets: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
enum Use {
    Contact,
    Coil,
    Net,
}

/// Parse every entry of the CROSS REFERENCE section, in printed order.
///
/// Returns an empty list if the printout has no such section.
pub fn parse(printout: &Printout) -> Result<Vec<XrefEntry>, Error> {
    let mut entries: Vec<XrefEntry> = Vec::new();
    let mut columns: Option<(usize, usize)> = None;
    let mut current_use = Use::Net;

    for page in printout.section(SECTION) {
        for (line_no, line) in &page.lines {
            let line_no = *line_no;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(cols) = header_columns(line) {
                columns = Some(cols);
                continue;
            }
            if let Some(rest) = line.strip_prefix(CONTACT_PREFIX) {
                current_use = Use::Contact;
                add_nets(&mut entries, line_no, rest, current_use)?;
            } else if let Some(rest) = line.strip_prefix(COIL_PREFIX) {
                current_use = Use::Coil;
                add_nets(&mut entries, line_no, rest, current_use)?;
            } else if line.starts_with(' ') {
                if line.trim_start().starts_with("N.") {
                    add_nets(&mut entries, line_no, line, current_use)?;
                }
                // Other indented lines (e.g. "Network No.") are page furniture.
            } else {
                let (sym_col, comment_col) = columns.ok_or_else(|| Error::MissingHeader {
                    section: SECTION.to_string(),
                    page: page.number,
                })?;
                entries.push(parse_heading(line_no, line, sym_col, comment_col)?);
                current_use = Use::Net;
            }
        }
    }
    Ok(entries)
}

/// `  ADDRESS     SYMBOL   COMMENT` → (symbol column, comment column).
fn header_columns(line: &str) -> Option<(usize, usize)> {
    if !line.trim_start().starts_with("ADDRESS") {
        return None;
    }
    Some((line.find("SYMBOL")?, line.find("COMMENT")?))
}

fn parse_heading(
    line_no: usize,
    line: &str,
    sym_col: usize,
    comment_col: usize,
) -> Result<XrefEntry, Error> {
    let first = line.split_whitespace().next().unwrap_or("");
    let entry = |key, symbol: &str, comment: &str| XrefEntry {
        key,
        symbol: symbol.to_string(),
        comment: comment.to_string(),
        line: line_no,
        contacts: Vec::new(),
        coils: Vec::new(),
        nets: Vec::new(),
    };

    // Function entry: "TMR   No.1".
    if let Some(no) = line[first.len()..].trim().strip_prefix("No.") {
        let number = no
            .trim()
            .parse()
            .map_err(|_| Error::syntax(line_no, format!("bad function number {no:?}")))?;
        let key = XrefKey::Function {
            name: first.to_string(),
            number,
        };
        return Ok(entry(key, "", ""));
    }

    let address: Address = first
        .parse()
        .map_err(|e| Error::syntax(line_no, format!("bad address {first:?}: {e}")))?;
    Ok(entry(
        XrefKey::Address(address),
        field(line, sym_col, comment_col),
        field(line, comment_col, usize::MAX),
    ))
}

fn add_nets(entries: &mut [XrefEntry], line_no: usize, text: &str, kind: Use) -> Result<(), Error> {
    let entry = entries
        .last_mut()
        .ok_or_else(|| Error::syntax(line_no, "net list before any address"))?;
    let list = match kind {
        Use::Contact => &mut entry.contacts,
        Use::Coil => &mut entry.coils,
        Use::Net => &mut entry.nets,
    };
    for token in text.split_whitespace() {
        let n = token
            .strip_prefix("N.")
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| Error::syntax(line_no, format!("bad net reference {token:?}")))?;
        list.push(n);
    }
    Ok(())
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

              ***     CROSS REFERENCE     ***                    PAGE   1
                                        Network No.
  ADDRESS     SYMBOL   COMMENT

X0010.0       START    CYCLE START BUTTON
-||- -|/|- :  N.00052  N.00054  N.00056  N.00058  N.00059  N.00060  N.00061
              N.00064
-()- -(/)- :  N.00003

Y0002.1       LAMP
-()- -(/)- :  N.00010
[SHOP]

              ***     CROSS REFERENCE     ***                    PAGE   2
                                        Network No.
  ADDRESS     SYMBOL   COMMENT

R0190         DATA0
              N.00039  N.00040

R0970
              N.00017

TMRB  No.4
              N.00421
";

    fn sample() -> Vec<XrefEntry> {
        parse(&Printout::from_text(SAMPLE)).unwrap()
    }

    fn addr(s: &str) -> XrefKey {
        XrefKey::Address(s.parse().unwrap())
    }

    #[test]
    fn bit_address_with_contacts_and_coils() {
        let e = &sample()[0];
        assert_eq!(e.key, addr("X10.0"));
        assert_eq!(e.symbol, "START");
        assert_eq!(e.comment, "CYCLE START BUTTON");
        assert_eq!(e.contacts, [52, 54, 56, 58, 59, 60, 61, 64]);
        assert_eq!(e.coils, [3]);
        assert!(e.nets.is_empty());
    }

    #[test]
    fn entries_across_pages() {
        let e = sample();
        assert_eq!(e.len(), 5);
        assert_eq!(e[1].key, addr("Y2.1"));
        assert_eq!(e[1].coils, [10]);
        assert_eq!(e[2].key, addr("R190"));
        assert_eq!(e[2].symbol, "DATA0");
        assert_eq!(e[2].nets, [39, 40]);
        assert_eq!(e[3].symbol, "");
        assert_eq!(e[3].nets, [17]);
    }

    #[test]
    fn function_entries() {
        let e = &sample()[4];
        assert_eq!(
            e.key,
            XrefKey::Function {
                name: "TMRB".into(),
                number: 4
            }
        );
        assert_eq!(e.nets, [421]);
    }

    #[test]
    fn bad_net_reference_is_an_error() {
        let text = "***  CROSS REFERENCE  ***  PAGE 1\n  ADDRESS     SYMBOL   COMMENT\n\
                    X0000.0\n-||- -|/|- :  N.000x1\n";
        let err = parse(&Printout::from_text(text)).unwrap_err();
        assert!(matches!(err, Error::Syntax { line: 4, .. }), "{err}");
    }
}
