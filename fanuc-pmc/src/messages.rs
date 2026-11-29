//! Alarm messages: an index of start offsets and a byte-reversed text block.
//!
//! Slot k belongs to bit A(k / 8).(k % 8). Its text runs from offset k to
//! offset k + 1 (the last to the end of the block); equal offsets mean the
//! slot has no message. Verified on the reference ROM: every one of the 42
//! messages starts with the alarm number in the symbol of its A bit.

use redel_core::{Address, Area, Message};

use crate::Error;
use crate::header::Header;
use crate::le::{bytes, u16_at};

/// Number of message slots (A0.0–A24.7).
pub const RB2_MESSAGE_SLOTS: usize = 200;

/// Decode the non-empty messages, in bit order.
pub fn decode(image: &[u8], header: &Header) -> Result<Vec<Message>, Error> {
    let text: Vec<u8> = bytes(image, header.messages.start, header.messages.len())?
        .iter()
        .rev()
        .copied()
        .collect();
    let offsets = (0..RB2_MESSAGE_SLOTS)
        .map(|k| u16_at(image, header.message_index + 2 * k).map(usize::from))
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
    fn offsets_outside_the_block_are_errors() {
        let mut img = image(&[(0, "X")]);
        img[0x100 + 2 * 5] = 0x50; // slot 5 starts far past the 1-byte block
        let header = Header::parse(&img).unwrap();
        assert!(decode(&img, &header).is_err());
    }
}
