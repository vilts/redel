//! Bounds-checked little-endian reads.

use crate::Error;

/// `len` bytes at `offset`, or [`Error::Truncated`].
pub fn bytes(data: &[u8], offset: usize, len: usize) -> Result<&[u8], Error> {
    offset
        .checked_add(len)
        .and_then(|end| data.get(offset..end))
        .ok_or(Error::Truncated {
            offset,
            len,
            size: data.len(),
        })
}

pub fn u16_at(data: &[u8], offset: usize) -> Result<u16, Error> {
    let b = bytes(data, offset, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

pub fn u32_at(data: &[u8], offset: usize) -> Result<u32, Error> {
    let b = bytes(data, offset, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn i32_at(data: &[u8], offset: usize) -> Result<i32, Error> {
    let b = bytes(data, offset, 4)?;
    Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian() {
        let d = [0xE8, 0x03, 0xBE, 0xFB, 0xFF, 0xFF];
        assert_eq!(u16_at(&d, 0), Ok(1000));
        assert_eq!(i32_at(&d, 2), Ok(-1090));
        assert_eq!(u32_at(&d, 2), Ok(0xFFFF_FBBE));
    }

    #[test]
    fn out_of_range_is_truncated_error() {
        let d = [0u8; 3];
        assert_eq!(
            u16_at(&d, 2),
            Err(Error::Truncated {
                offset: 2,
                len: 2,
                size: 3
            })
        );
        assert!(bytes(&d, usize::MAX, 2).is_err());
    }
}
