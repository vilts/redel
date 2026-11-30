//! Alarm messages: an index of start offsets and a byte-reversed text block.
//!
//! Slot k belongs to bit A(k / 8).(k % 8). Its text runs from offset k to
//! offset k + 1 (the last to the end of the block); equal offsets mean the
//! slot has no message. Verified on the reference ROM: every one of the 42
//! messages starts with the alarm number in the symbol of its A bit.
//!
//! The 30i-series memory-card saves use the same scheme with more slots
//! and 32-bit offsets ([`MessageIndex::SERIES_30I`]).

use redel_core::{Address, Area, Message};

use crate::Error;
use crate::header::Header;
use crate::le::{bytes, u16_at, u32_at};

/// Number of RB2 message slots (A0.0–A24.7).
pub const RB2_MESSAGE_SLOTS: usize = 200;

/// Shape of the message index: slot count and offset width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageIndex {
    pub slots: usize,
    /// Bytes per offset: 2 or 4.
    pub offset_len: usize,
}

impl MessageIndex {
    pub const RB2: Self = Self {
        slots: RB2_MESSAGE_SLOTS,
        offset_len: 2,
    };
    /// A0.0–A249.7, u32 offsets.
    pub const SERIES_30I: Self = Self {
        slots: 2000,
        offset_len: 4,
    };
}

/// Decode the non-empty RB2 messages, in bit order.
pub fn decode(image: &[u8], header: &Header) -> Result<Vec<Message>, Error> {
    decode_with(image, header, MessageIndex::RB2)
}

/// Decode the non-empty messages with a given index shape, in bit order.
pub fn decode_with(
    image: &[u8],
    header: &Header,
    index: MessageIndex,
) -> Result<Vec<Message>, Error> {
    if header.messages.is_empty() {
        return Ok(Vec::new());
    }
    let text: Vec<u8> = bytes(image, header.messages.start, header.messages.len())?
        .iter()
        .rev()
        .copied()
        .collect();
    let offsets = (0..index.slots)
        .map(|k| {
            let at = header.message_index + index.offset_len * k;
            if index.offset_len == 4 {
                u32_at(image, at).map(|v| v as usize)
            } else {
                u16_at(image, at).map(usize::from)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    let area = Area::new('A').expect("valid area letter");
    let mut out = Vec::new();
    for (k, &start) in offsets.iter().enumerate() {
        let end = offsets.get(k + 1).copied().unwrap_or(text.len());
        let raw = text.get(start..end).ok_or_else(|| {
            Error::BadHeader(format!(
                "message {k}: range {start}..{end} outside the {}-byte text block",
                text.len()
            ))
        })?;
        let s: String = raw.iter().map(|&b| b as char).collect();
        let s = s.trim();
        if !s.is_empty() {
            out.push(Message {
                address: Address::bit(area, (k / 8) as u32, (k % 8) as u8),
                text: s.to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::tests::{header_image, put_u32};

    /// Image with an index at 0x100 and the reversed text ending at 0x3FF.
    fn image(slots: &[(usize, &str)]) -> Vec<u8> {
        let mut text = Vec::new();
        let mut offsets = vec![0u16; RB2_MESSAGE_SLOTS];
        let mut by_slot = vec![""; RB2_MESSAGE_SLOTS];
        for &(k, t) in slots {
            by_slot[k] = t;
        }
        for (k, t) in by_slot.iter().enumerate() {
            offsets[k] = text.len() as u16;
            text.extend_from_slice(t.as_bytes());
        }
        header_image(0x600, |img| {
            for (k, o) in offsets.iter().enumerate() {
                img[0x100 + 2 * k..0x102 + 2 * k].copy_from_slice(&o.to_le_bytes());
            }
            let start = 0x600 - text.len();
            let rev: Vec<u8> = text.iter().rev().copied().collect();
            img[start..].copy_from_slice(&rev);
            put_u32(img, 0x20, 0x100);
            put_u32(img, 0x24, 0x5FF);
            put_u32(img, 0x28, (-(text.len() as i32)) as u32);
            put_u32(img, 0x30, 0x300);
            put_u32(img, 0x38, 0x300);
            put_u32(img, 0x40, 0x2FF);
            put_u32(img, 0x54, 0x80);
        })
    }

    #[test]
    fn slots_map_to_a_bits() {
        let img = image(&[(0, "1000 STOP"), (17, "1021 DOOR OPEN"), (199, "LAST")]);
        let header = Header::parse(&img).unwrap();
        let m = decode(&img, &header).unwrap();
        let shown: Vec<String> = m
            .iter()
            .map(|m| format!("{} {}", m.address, m.text))
            .collect();
        assert_eq!(
            shown,
            ["A0.0 1000 STOP", "A2.1 1021 DOOR OPEN", "A24.7 LAST"]
        );
    }

    #[test]
    fn wide_index_reaches_a249() {
        let text = b"2000 COOLANT";
        let img = header_image(0x4000, |img| {
            for k in 0..2000 {
                let o: u32 = if k <= 400 { 0 } else { text.len() as u32 };
                put_u32(img, 0x100 + 4 * k, o);
            }
            let rev: Vec<u8> = text.iter().rev().copied().collect();
            img[0x4000 - text.len()..].copy_from_slice(&rev);
            put_u32(img, 0x20, 0x100);
            put_u32(img, 0x24, 0x3FFF);
            put_u32(img, 0x28, (-(text.len() as i32)) as u32);
            put_u32(img, 0x30, 0x2100);
            put_u32(img, 0x38, 0x2100);
            put_u32(img, 0x40, 0x20FF);
            put_u32(img, 0x54, 0x80);
        });
        let header = Header::parse(&img).unwrap();
        let m = decode_with(&img, &header, MessageIndex::SERIES_30I).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(
            format!("{} {}", m[0].address, m[0].text),
            "A50.0 2000 COOLANT"
        );
    }

    #[test]
    fn offsets_outside_the_block_are_errors() {
        let mut img = image(&[(0, "X")]);
        img[0x100 + 2 * 5] = 0x50; // slot 5 starts far past the 1-byte block
        let header = Header::parse(&img).unwrap();
        assert!(decode(&img, &header).is_err());
    }
}
