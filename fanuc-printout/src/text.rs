//! Turning raw printout bytes into plain text lines.

/// Decode raw printout bytes into text with one `\n` per line.
///
/// - Bytes are read as Latin-1, so any input decodes.
/// - Printer escape sequences are removed: `ESC l n` (left margin, one
///   parameter byte) and other two-byte `ESC x` sequences.
/// - `CR` and other control characters except `LF` and `TAB` are dropped.
///
/// Line count is preserved, so line numbers match the original file.
pub fn clean(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let b = raw[i];
        match b {
            0x1B => {
                // ESC l takes one parameter byte; others take none.
                let cmd = raw.get(i + 1).copied();
                i += if cmd == Some(b'l') { 3 } else { 2 };
                continue;
            }
            b'\n' | b'\t' => out.push(b as char),
            0x00..=0x1F | 0x7F => {}
            _ => out.push(b as char),
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escapes_and_crlf() {
        let raw = b"\x1b2\x1bl\x01[SHOP]\r\n\r\nX\x0c\tY\r\n";
        assert_eq!(clean(raw), "[SHOP]\n\nX\tY\n");
    }

    #[test]
    fn escape_at_end_of_input_is_safe() {
        assert_eq!(clean(b"A\x1b"), "A");
        assert_eq!(clean(b"A\x1bl"), "A");
    }

    #[test]
    fn decodes_latin1() {
        assert_eq!(clean(b"\xb0C"), "\u{b0}C");
    }
}
