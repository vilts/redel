//! Symbols of 30i-series PMC memory-card saves (seen on a 31i-A, PMC 40A2,
//! and on a 0i-TF, which uses the fixed table).
//!
//! The image header is laid out like the RB2 one ([`Header::parse_with`]),
//! but symbols come in one of two tables:
//!
//! - **Record table** (main PMC): variable-length records found through
//!   the header words at 0xE4 (count), 0xE8 (start) and 0xEC (length).
//!   Each record is `u16 length` (whole record), `u16 kind`, `u32 address`,
//!   then the name, a TAB, the comment, and NUL padding. Either text may be
//!   empty.
//! - **Fixed table** (e.g. the safety PMC): the RB2 table with 24-byte
//!   entries: `u32 address`, a 16-character name and the `u32` start of
//!   the comment in the byte-reversed comment block.
//!
//! An address is a class in its upper 16 bits and a bit number in its
//! lower 16 bits. G, F, X, Y, R (also the system relays from R9000), A, K
//! and D were checked against the CNC's PMC signal-status screen (X/Y in two
//! I/O channels), and so were T, C, E and N on a 0i-TF; P and L are
//! inferred; the rest get [`PLACEHOLDER_AREAS`]. See
//! `docs/31i-pmc-format.md`.

use redel_core::{Address, Area, Symbol};

use crate::Error;
use crate::header::Header;
use crate::le::{bytes, u16_at, u32_at};

/// Size of one fixed-table entry.
pub const SYMBOL_ENTRY_LEN: usize = 24;
/// Name length in a fixed-table entry.
const NAME_LEN: usize = 16;
/// Record-table header words: count, start, length.
const RECORD_TABLE: [usize; 3] = [0xE4, 0xE8, 0xEC];
/// Smallest record: length, kind and address with no text.
const RECORD_HEAD: usize = 8;
/// Record kind of a bit symbol; other kinds name bytes.
const KIND_BIT: u16 = 0;

/// Decoded symbols, and how many entries had an address class that is
/// not known yet (those are left out).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Symbols {
    pub symbols: Vec<Symbol>,
    pub undecoded: usize,
}

/// Placeholder area letters for address classes not identified yet, with
/// the class they stand for. No FANUC area uses these letters.
pub const PLACEHOLDER_AREAS: &[(char, &str)] = &[('J', "class 0x70")];

/// Decode a 32-bit address, as stored in the symbol table and the ladder.
/// `byte` asks for a byte address, which must then start on a bit 0.
/// Returns `None` for unknown classes and ranges.
///
/// X and Y come in I/O channels: class 0xD0 is X0/Y0 onwards, class 0xE0
/// X200/Y200 onwards. The second-level ladder reads input banks through
/// synchronised copies at a fixed offset (X at 0x1000, F at 0x3000); those
/// decode to the same address as the bank itself.
pub fn decode_address(raw: u32, byte: bool) -> Option<Address> {
    let class = raw >> 16;
    let n = raw & 0xFFFF;
    // Y then X (bit numbers), from byte `first` of the channel.
    let io = |first: u32| match n {
        0x000..0x400 => Some(('Y', 8 * first + n)),
        0x400..0x800 => Some(('X', 8 * first + n - 0x400)),
        0x1000..0x1400 => Some(('X', 8 * first + n - 0x1000)),
        _ => None,
    };
    let (letter, bit) = match class {
        0x0000 => ('A', n.checked_sub(0x20)?),
        0x0020 => ('R', n),
        // System relays, R9000 onwards.
        0x0030 => ('R', 8 * 9000 + n),
        0x0038 => ('L', n),
        0x003C => ('P', n),
        // Timers, 2 bytes each: timer n at T 2(n-1).
        0x0040 => ('T', n),
        0x0060 => ('K', n),
        0x0070 => ('J', n),
        // Counters, 4 bytes each (preset, current value).
        0x0080 => ('C', n),
        // Data table, D0 onwards.
        0x00A0 => ('D', n),
        // Extra relays (0i-F), E0 onwards.
        0x00C0 => ('E', n),
        0x00D0 => io(0)?,
        0x00E0 => io(200)?,
        // N area (0i-F), N0 onwards.
        0x0120 => ('N', n),
        0x0140 => match n {
            0x0000..0x1800 => ('G', n),
            0x1800..0x3000 => ('F', n - 0x1800),
            0x3000..0x4800 => ('F', n - 0x3000),
            _ => return None,
        },
        _ => return None,
    };
    let area = Area::new(letter)?;
    if byte {
        (bit % 8 == 0).then(|| Address::byte(area, bit / 8))
    } else {
        Some(Address::bit(area, bit / 8, (bit % 8) as u8))
    }
}

/// Decode whichever symbol table the image has.
pub fn decode(image: &[u8], header: &Header) -> Result<Symbols, Error> {
    match record_table(image)? {
        Some((count, start, len)) => decode_records(image, count, start, len),
        None => decode_fixed(image, header),
    }
}

/// The record table's (count, start, length), if the header has one.
fn record_table(image: &[u8]) -> Result<Option<(usize, usize, usize)>, Error> {
    let [count, start, len] = RECORD_TABLE.map(|o| u32_at(image, o));
    let (count, start, len) = (count?, start?, len?);
    let unset = |v: u32| v == 0 || v == u32::MAX;
    if unset(start) || unset(len) || unset(count) {
        return Ok(None);
    }
    Ok(Some((count as usize, start as usize, len as usize)))
}

fn decode_records(image: &[u8], count: usize, start: usize, len: usize) -> Result<Symbols, Error> {
    let table = bytes(image, start, len)?;
    let mut out = Symbols::default();
    let mut at = 0;
    let mut index = 0;
    while at < table.len() {
        let bad = |message: String| Error::BadSymbol { index, message };
        let rec_len = usize::from(u16_at(table, at)?);
        let kind = u16_at(table, at + 2)?;
        let raw = u32_at(table, at + 4)?;
        if rec_len < RECORD_HEAD || at + rec_len > table.len() {
            return Err(bad(format!(
                "record length {rec_len} at table offset {at:#x} does not fit the {len}-byte table"
            )));
        }
        let text = &table[at + RECORD_HEAD..at + rec_len];
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        let (name, comment) = match text.iter().position(|&b| b == b'\t') {
            Some(tab) => (&text[..tab], &text[tab + 1..]),
            None => (text, &text[..0]),
        };
        push(&mut out, raw, kind != KIND_BIT, name, comment);
        at += rec_len;
        index += 1;
    }
    if index != count {
        return Err(Error::BadHeader(format!(
            "symbol record table holds {index} records, header says {count}"
        )));
    }
    Ok(out)
}

fn decode_fixed(image: &[u8], header: &Header) -> Result<Symbols, Error> {
    let comments: Vec<u8> = bytes(image, header.comments.start, header.comments.len())?
        .iter()
        .rev()
        .copied()
        .collect();
    let count = header.bit_symbols + header.byte_symbols;
    let entry = |index: usize| -> Result<(u32, &[u8], usize), Error> {
        let at = header.symbols + index * SYMBOL_ENTRY_LEN;
        Ok((
            u32_at(image, at)?,
            bytes(image, at + 4, NAME_LEN)?,
            u32_at(image, at + 4 + NAME_LEN)? as usize,
        ))
    };
    let mut out = Symbols::default();
    for index in 0..count {
        let (raw, name, start) = entry(index)?;
        let end = if index + 1 < count {
            entry(index + 1)?.2
        } else {
            comments.len()
        };
        let comment = comments.get(start..end).ok_or_else(|| Error::BadSymbol {
            index,
            message: format!(
                "comment range {start}..{end} outside the {}-byte comment block",
                comments.len()
            ),
        })?;
        push(&mut out, raw, index >= header.bit_symbols, name, comment);
    }
    Ok(out)
}

/// Add one entry; entries with neither name nor comment are skipped.
fn push(out: &mut Symbols, raw: u32, byte: bool, name: &[u8], comment: &[u8]) {
    let name = latin1(name).trim().to_string();
    let comment = latin1(comment).trim().to_string();
    if name.is_empty() && comment.is_empty() {
        return;
    }
    match decode_address(raw, byte) {
        Some(address) => out.symbols.push(Symbol {
            address,
            name,
            comment,
        }),
        None => out.undecoded += 1,
    }
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::tests::{header_image, put_u32};

    fn addr(raw: u32, byte: bool) -> String {
        decode_address(raw, byte).map_or("-".into(), |a| a.to_string())
    }

    #[test]
    fn address_classes() {
        // Checked on the CNC's signal-status screen.
        assert_eq!(addr(0x0140_0044, false), "G8.4"); // *ESP
        assert_eq!(addr(0x0140_1807, false), "F0.7"); // OP
        assert_eq!(addr(0x0020_0052, false), "R10.2");
        assert_eq!(addr(0x00D0_0411, false), "X2.1");
        assert_eq!(addr(0x00D0_002E, false), "Y5.6");
        assert_eq!(addr(0x0000_0020, false), "A0.0");
        assert_eq!(addr(0x0060_0019, false), "K3.1");
        // Byte symbols start on bit 0.
        assert_eq!(addr(0x0140_0060, true), "G12");
        assert_eq!(addr(0x0140_0061, true), "-");
        // Synchronised copies of the input banks.
        assert_eq!(addr(0x00D0_1011, false), "X2.1");
        assert_eq!(addr(0x0140_3006, false), "F0.6");
        // Second I/O channel; inferred and placeholder classes.
        assert_eq!(addr(0x003C_0008, true), "P1");
        assert_eq!(addr(0x00E0_0405, false), "X200.5");
        assert_eq!(addr(0x00E0_0028, true), "Y205");
        // Timers, counters, extra relays and the N area (0i-F).
        assert_eq!(addr(0x0040_0010, true), "T2");
        assert_eq!(addr(0x0080_01F0, true), "C62");
        assert_eq!(addr(0x00C0_DAC1, false), "E7000.1");
        assert_eq!(addr(0x0120_0320, false), "N100.0");
        // Unknown class or range, and A below its base.
        assert_eq!(addr(0x0050_0000, false), "-");
        assert_eq!(addr(0x00D0_0900, false), "-");
        assert_eq!(addr(0x0000_001F, false), "-");
    }

    fn record(kind: u16, raw: u32, text: &str) -> Vec<u8> {
        let mut body = text.as_bytes().to_vec();
        body.push(0);
        while !(RECORD_HEAD + body.len()).is_multiple_of(4) {
            body.push(0);
        }
        let mut r = ((RECORD_HEAD + body.len()) as u16).to_le_bytes().to_vec();
        r.extend_from_slice(&kind.to_le_bytes());
        r.extend_from_slice(&raw.to_le_bytes());
        r.extend(body);
        r
    }

    fn record_image(records: &[Vec<u8>], count: usize) -> Vec<u8> {
        let table: Vec<u8> = records.concat();
        header_image(0x800, |img| {
            img[0x400..0x400 + table.len()].copy_from_slice(&table);
            put_u32(img, 0x24, 0x7F);
            put_u32(img, 0x30, 0x400);
            put_u32(img, 0x38, 0x400);
            put_u32(img, 0x40, 0x3FF);
            put_u32(img, 0x54, 0x80);
            put_u32(img, 0xE4, count as u32);
            put_u32(img, 0xE8, 0x400);
            put_u32(img, 0xEC, table.len() as u32);
        })
    }

    fn show(s: &Symbols) -> Vec<String> {
        s.symbols
            .iter()
            .map(|s| format!("{} {} [{}]", s.address, s.name, s.comment))
            .collect()
    }

    #[test]
    fn decodes_record_table() {
        let recs = [
            record(0, 0x0140_0044, "*ESP\tEMERGENCY STOP"),
            record(1, 0x0140_0060, "*FV\tFEEDRATE OVERRIDE"),
            record(0, 0x0020_0039, "\tLAMP TEST"),
            record(0, 0x0020_0063, ""),
            record(0, 0x0050_0405, "UNKNOWN"),
            record(0, 0x00D0_0411, "SW1"),
        ];
        let img = record_image(&recs, recs.len());
        let s = decode(&img, &Header::parse_with(&img, SYMBOL_ENTRY_LEN).unwrap()).unwrap();
        assert_eq!(
            show(&s),
            [
                "G8.4 *ESP [EMERGENCY STOP]",
                "G12 *FV [FEEDRATE OVERRIDE]",
                "R7.1  [LAMP TEST]",
                "X2.1 SW1 []",
            ]
        );
        assert_eq!(s.undecoded, 1);
    }

    #[test]
    fn record_count_and_lengths_are_checked() {
        let recs = [record(0, 0x0140_0044, "*ESP")];
        let img = record_image(&recs, 2);
        let h = Header::parse_with(&img, SYMBOL_ENTRY_LEN).unwrap();
        assert!(matches!(decode(&img, &h), Err(Error::BadHeader(_))));

        let mut bad = recs[0].clone();
        bad[0] = 4;
        let img = record_image(&[bad], 1);
        let h = Header::parse_with(&img, SYMBOL_ENTRY_LEN).unwrap();
        assert!(matches!(decode(&img, &h), Err(Error::BadSymbol { .. })));
    }

    #[test]
    fn decodes_fixed_table() {
        let entries = [
            (0x0020_0000u32, "RUN", "RUN LAMP"),
            (0x0020_1F42, "", "COMMENT ONLY"),
            (0x0140_1833, "BIT6", ""),
        ];
        let mut table = Vec::new();
        let mut comments = Vec::new();
        for (raw, name, comment) in entries {
            table.extend_from_slice(&raw.to_le_bytes());
            table.extend_from_slice(format!("{name:<16}").as_bytes());
            table.extend_from_slice(&(comments.len() as u32).to_le_bytes());
            comments.extend_from_slice(comment.as_bytes());
        }
        let img = header_image(0x800, |img| {
            img[0x400..0x400 + table.len()].copy_from_slice(&table);
            let rev: Vec<u8> = comments.iter().rev().copied().collect();
            img[0x800 - rev.len()..].copy_from_slice(&rev);
            put_u32(img, 0x24, 0x7F);
            put_u32(img, 0x30, 0x400);
            put_u32(img, 0x34, 3);
            put_u32(img, 0x38, 0x400 + 3 * 24);
            put_u32(img, 0x40, 0x7FF);
            put_u32(img, 0x44, comments.len() as u32);
            put_u32(img, 0x54, 0x80);
            put_u32(img, 0xE8, 0xFFFF_FFFF);
        });
        let s = decode(&img, &Header::parse_with(&img, SYMBOL_ENTRY_LEN).unwrap()).unwrap();
        assert_eq!(
            show(&s),
            [
                "R0.0 RUN [RUN LAMP]",
                "R1000.2  [COMMENT ONLY]",
                "F6.3 BIT6 []",
            ]
        );
    }
}
