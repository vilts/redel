//! The RB2 symbol table and its comment text.
//!
//! Each 10-byte entry holds an operand (u16), a 6-character name and the
//! start offset (u16) of its comment in the comment block. The block is
//! stored byte-reversed; a comment runs up to the next entry's offset,
//! and an empty range means no comment.
//!
//! Bit-address entries come first, then byte-address entries; the header
//! gives both counts.

use redel_core::Symbol;

use crate::Error;
use crate::address_map::{AddressMap, RB2_SYMBOL_TABLE};
use crate::header::{Header, SYMBOL_ENTRY_LEN};
use crate::le::{bytes, u16_at};

/// Name length in an entry.
const NAME_LEN: usize = 6;

/// Decode the symbol table with the RB2 address encoding.
pub fn decode(image: &[u8], header: &Header) -> Result<Vec<Symbol>, Error> {
    decode_with(image, header, &RB2_SYMBOL_TABLE)
}

/// Decode the symbol table with a given address encoding.
pub fn decode_with(image: &[u8], header: &Header, map: &AddressMap) -> Result<Vec<Symbol>, Error> {
    let comments: Vec<u8> = bytes(image, header.comments.start, header.comments.len())?
        .iter()
        .rev()
        .copied()
        .collect();

    let count = header.bit_symbols + header.byte_symbols;
    let mut raw = Vec::with_capacity(count);
    for index in 0..count {
        let at = header.symbols + index * SYMBOL_ENTRY_LEN;
        let operand = u16_at(image, at)?;
        let name = bytes(image, at + 2, NAME_LEN)?;
        let comment_start = usize::from(u16_at(image, at + 2 + NAME_LEN)?);
        raw.push((operand, name, comment_start));
    }

    let mut symbols = Vec::with_capacity(count);
    for (index, &(operand, name, start)) in raw.iter().enumerate() {
        let bad = |message: String| Error::BadSymbol { index, message };

        let address = if index < header.bit_symbols {
            map.decode_bit_address(operand)
        } else {
            map.decode_byte_address(operand)
        }
        .ok_or_else(|| bad(format!("operand {operand:#06x} is outside the address map")))?;

        let end = raw.get(index + 1).map_or(comments.len(), |r| r.2);
        let comment = comments.get(start..end).ok_or_else(|| {
            bad(format!(
                "comment range {start}..{end} outside the {}-byte comment block",
                comments.len()
            ))
        })?;

        symbols.push(Symbol {
            address,
            name: latin1(name).trim_end().to_string(),
            comment: latin1(comment).trim().to_string(),
        });
    }
    Ok(symbols)
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::tests::{header_image, put_u32};

    /// Image with a symbol table at 0x100 and comments ending at 0x3FF.
    fn image(entries: &[(u16, &str, &str)], bit_count: usize) -> Vec<u8> {
        let mut comment_block = Vec::new();
        let mut table = Vec::new();
        for (operand, name, comment) in entries {
            table.extend_from_slice(&operand.to_le_bytes());
            table.extend_from_slice(format!("{name:<6}").as_bytes());
            table.extend_from_slice(&(comment_block.len() as u16).to_le_bytes());
            comment_block.extend_from_slice(comment.as_bytes());
        }
        header_image(0x400, |img| {
            img[0x100..0x100 + table.len()].copy_from_slice(&table);
            let start = 0x400 - comment_block.len();
            let reversed: Vec<u8> = comment_block.iter().rev().copied().collect();
            img[start..].copy_from_slice(&reversed);

            put_u32(img, 0x24, 0x7F);
            put_u32(img, 0x30, 0x100);
            put_u32(img, 0x34, bit_count as u32);
            put_u32(img, 0x38, 0x100 + 10 * bit_count as u32);
            put_u32(img, 0x3C, (entries.len() - bit_count) as u32);
            put_u32(img, 0x40, 0x3FF);
            put_u32(img, 0x44, comment_block.len() as u32);
            put_u32(img, 0x54, 0x80);
        })
    }

    fn decode_image(img: &[u8]) -> Result<Vec<Symbol>, Error> {
        decode(img, &Header::parse(img).unwrap())
    }

    #[test]
    fn decodes_names_addresses_and_comments() {
        let img = image(
            &[
                (0x0044, "STOP", "STOP BUTTON"),
                (0x34D0, "*LAMP", ""),
                (0x34D1, "RUN", "RUNNING"),
                (0x0758, "DATA0", ""),
            ],
            3,
        );
        let s = decode_image(&img).unwrap();
        let show: Vec<String> = s
            .iter()
            .map(|s| format!("{} {} [{}]", s.address, s.name, s.comment))
            .collect();
        assert_eq!(
            show,
            [
                "G8.4 STOP [STOP BUTTON]",
                "R0.0 *LAMP []",
                "R0.1 RUN [RUNNING]",
                "R190 DATA0 []",
            ]
        );
    }

    #[test]
    fn comment_offsets_out_of_range_are_errors() {
        let mut img = image(&[(0x0044, "A", "X"), (0x0045, "B", "")], 2);
        // Second entry's comment offset beyond the 1-byte block.
        img[0x100 + 10 + 8] = 5;
        let err = decode_image(&img).unwrap_err();
        assert!(matches!(err, Error::BadSymbol { index: 0, .. }), "{err}");
    }

    #[test]
    fn operand_outside_map_is_an_error() {
        let img = image(&[(0x0044, "A", ""), (0xFFFF, "B", "")], 1);
        let err = decode_image(&img).unwrap_err();
        assert!(matches!(err, Error::BadSymbol { index: 1, .. }), "{err}");
    }
}
