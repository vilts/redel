//! Title data: fixed-width, space-padded ASCII fields at the title pointer.

use redel_core::InfoField;

use crate::Error;
use crate::le::bytes;

/// (offset from the title start, length, label). The last two lengths are
/// inferred; the rest are measured against the printout's TITLE DATA page.
pub const RB2_TITLE_FIELDS: &[(usize, usize, &str)] = &[
    (0x00, 32, "Machine tool builder"),
    (0x20, 32, "Machine tool name"),
    (0x40, 32, "PMC & NC name"),
    (0x60, 4, "PMC program no."),
    (0x64, 2, "Edition no."),
    (0x66, 32, "Program drawing no."),
    (0x86, 16, "Date of programming"),
    (0x96, 32, "Program designed by"),
    (0xB6, 32, "ROM written by"),
    (0xD6, 42, "Remarks"),
];

/// Decode the title fields at `start`. Empty fields are kept, so the
/// order and count always match [`RB2_TITLE_FIELDS`].
pub fn decode(image: &[u8], start: usize) -> Result<Vec<InfoField>, Error> {
    RB2_TITLE_FIELDS
        .iter()
        .map(|&(offset, len, label)| {
            let raw = bytes(image, start + offset, len)?;
            let value: String = raw
                .iter()
                .map(|&b| {
                    if b.is_ascii_graphic() || b == b' ' {
                        b as char
                    } else {
                        ' '
                    }
                })
                .collect();
            Ok(InfoField {
                label: label.to_string(),
                value: value.trim().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_padded_fields() {
        let mut img = vec![b' '; 0x200];
        img[0x100..0x105].copy_from_slice(b"SHOP ");
        img[0x160..0x164].copy_from_slice(b"P123");
        img[0x164] = 0xFF; // non-printable becomes blank
        let f = decode(&img, 0x100).unwrap();
        assert_eq!(f.len(), 10);
        assert_eq!(
            (f[0].label.as_str(), f[0].value.as_str()),
            ("Machine tool builder", "SHOP")
        );
        assert_eq!(f[3].value, "P123");
        assert_eq!(f[4].value, "");
    }

    #[test]
    fn truncated_image_is_an_error() {
        assert!(decode(&[0u8; 0x40], 0).is_err());
    }
}
