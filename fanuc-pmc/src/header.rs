//! The PMC-RB2 image header and its section pointer table.
//!
//! Field meanings are inferred from one ROM (every value agrees with where
//! the sections really are), so [`Header::parse`] cross-checks them.

use std::ops::Range;

use crate::Error;
use crate::le::{bytes, i32_at, u16_at, u32_at};

/// Magic word at offset 0x08 (`5A A5`).
pub const MAGIC: u16 = 0xA55A;
/// Size of one RB2 symbol table entry.
pub const SYMBOL_ENTRY_LEN: usize = 10;

/// Section locations read from the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// PMC control software series and edition, e.g. `407001`.
    pub software: String,
    pub title: usize,
    pub message_index: usize,
    /// Message text, stored byte-reversed.
    pub messages: Range<usize>,
    pub symbols: usize,
    /// Size of one symbol table entry.
    pub symbol_entry_len: usize,
    /// Number of bit-address symbols; byte-address symbols follow them.
    pub bit_symbols: usize,
    pub byte_symbols: usize,
    /// Comment text, stored byte-reversed.
    pub comments: Range<usize>,
    pub ladder: Range<usize>,
}

impl Header {
    /// Parse a header whose symbol table has RB2 entries.
    pub fn parse(image: &[u8]) -> Result<Self, Error> {
        Self::parse_with(image, SYMBOL_ENTRY_LEN)
    }

    /// Parse a header whose symbol table entries are `entry_len` bytes.
    pub fn parse_with(image: &[u8], entry_len: usize) -> Result<Self, Error> {
        let magic = u16_at(image, 0x08)?;
        if magic != MAGIC {
            return Err(Error::BadMagic(magic));
        }
        let ptr = |off: usize| u32_at(image, off).map(|v| v as usize);

        // Message length is stored negative (the text grows downwards),
        // comment length positive.
        let message_len = i32_at(image, 0x28)?;
        if message_len > 0 {
            return Err(Error::BadHeader(format!(
                "message text length {message_len} should be negative"
            )));
        }
        let messages = reversed_block(
            ptr(0x24)?,
            message_len.unsigned_abs() as usize,
            "message text",
        )?;
        let comments = reversed_block(ptr(0x40)?, ptr(0x44)?, "comment text")?;

        let symbols = ptr(0x30)?;
        let bit_symbols = ptr(0x34)?;
        let bit_end = ptr(0x38)?;
        if Some(bit_end)
            != bit_symbols
                .checked_mul(entry_len)
                .and_then(|n| n.checked_add(symbols))
        {
            return Err(Error::BadHeader(format!(
                "symbol table end {bit_end:#x} != start {symbols:#x} + {bit_symbols} x {entry_len}"
            )));
        }

        let ladder_len = ptr(0x50)?;
        let ladder_start = ptr(0x54)?;
        let ladder = ladder_start..ladder_start.saturating_add(ladder_len);

        let software = String::from_utf8_lossy(bytes(image, 0x78, 6)?).into_owned();

        let header = Self {
            software,
            title: ptr(0x18)?,
            message_index: ptr(0x20)?,
            messages,
            symbols,
            symbol_entry_len: entry_len,
            bit_symbols,
            byte_symbols: ptr(0x3C)?,
            comments,
            ladder,
        };
        header.check_bounds(image.len())?;
        Ok(header)
    }

    /// Byte range of the whole symbol table (bit and byte entries).
    pub fn symbol_table(&self) -> Range<usize> {
        let len = (self.bit_symbols + self.byte_symbols) * self.symbol_entry_len;
        self.symbols..self.symbols + len
    }

    fn check_bounds(&self, size: usize) -> Result<(), Error> {
        let sections = [
            ("message text", self.messages.clone()),
            ("symbol table", self.symbol_table()),
            ("comment text", self.comments.clone()),
            ("ladder", self.ladder.clone()),
        ];
        for (name, r) in sections {
            if r.end > size {
                return Err(Error::BadHeader(format!(
                    "{name} {:#x}..{:#x} runs past the image end {size:#x}",
                    r.start, r.end
                )));
            }
        }
        Ok(())
    }
}

/// A reversed text block given by its last byte and its length.
fn reversed_block(last: usize, len: usize, name: &str) -> Result<Range<usize>, Error> {
    let end = last
        .checked_add(1)
        .ok_or_else(|| Error::BadHeader(format!("{name}: last byte {last:#x}")))?;
    let start = end.checked_sub(len).ok_or_else(|| {
        Error::BadHeader(format!("{name}: length {len} exceeds last byte {last:#x}"))
    })?;
    Ok(start..end)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Minimal image with a header pointing at the given sections.
    pub fn header_image(size: usize, f: impl FnOnce(&mut [u8])) -> Vec<u8> {
        let mut img = vec![0xFF; size];
        img[..0x80].fill(0);
        img[0x08..0x0A].copy_from_slice(&[0x5A, 0xA5]);
        img[0x78..0x7E].copy_from_slice(b"407001");
        f(&mut img);
        img
    }

    pub fn put_u32(img: &mut [u8], off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn sample() -> Vec<u8> {
        header_image(0x400, |img| {
            put_u32(img, 0x18, 0x80);
            put_u32(img, 0x20, 0x100);
            put_u32(img, 0x24, 0x1FF);
            put_u32(img, 0x28, (-16i32) as u32);
            put_u32(img, 0x30, 0x200);
            put_u32(img, 0x34, 3);
            put_u32(img, 0x38, 0x200 + 30);
            put_u32(img, 0x3C, 1);
            put_u32(img, 0x40, 0x2FF);
            put_u32(img, 0x44, 20);
            put_u32(img, 0x50, 0x40);
            put_u32(img, 0x54, 0x300);
        })
    }

    #[test]
    fn parses_pointer_table() {
        let h = Header::parse(&sample()).unwrap();
        assert_eq!(h.software, "407001");
        assert_eq!(h.title, 0x80);
        assert_eq!(h.messages, 0x1F0..0x200);
        assert_eq!(h.symbol_table(), 0x200..0x228);
        assert_eq!(h.comments, 0x2EC..0x300);
        assert_eq!(h.ladder, 0x300..0x340);
    }

    #[test]
    fn rejects_bad_magic_and_inconsistent_pointers() {
        let mut img = sample();
        img[8] = 0;
        assert!(matches!(Header::parse(&img), Err(Error::BadMagic(_))));

        let mut img = sample();
        put_u32(&mut img, 0x38, 0x200 + 31);
        assert!(matches!(Header::parse(&img), Err(Error::BadHeader(_))));

        let mut img = sample();
        put_u32(&mut img, 0x50, 0x200);
        let err = Header::parse(&img).unwrap_err();
        assert!(err.to_string().contains("ladder"), "{err}");
    }
}
