//! Operand addresses: a memory area, a byte number and an optional bit.

use std::fmt;
use std::str::FromStr;

/// A memory area, named by one ASCII upper-case letter (`X`, `Y`, `R`, `D`, …).
///
/// The meaning of each letter belongs to the PLC family; the core only keeps the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Area(char);

impl Area {
    /// Create an area from its letter. Returns `None` unless it is `A`–`Z`.
    pub fn new(letter: char) -> Option<Self> {
        letter.is_ascii_uppercase().then_some(Self(letter))
    }

    /// The area letter.
    pub fn letter(self) -> char {
        self.0
    }
}

impl fmt::Display for Area {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An operand address such as `X1008.4` (bit) or `R970` (byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    pub area: Area,
    pub byte: u32,
    /// Bit number 0–7, or `None` for a byte address.
    pub bit: Option<u8>,
}

impl Address {
    /// A bit address. Panics if `bit > 7`.
    pub fn bit(area: Area, byte: u32, bit: u8) -> Self {
        assert!(bit <= 7, "bit number {bit} out of range 0-7");
        Self {
            area,
            byte,
            bit: Some(bit),
        }
    }

    /// A byte address.
    pub fn byte(area: Area, byte: u32) -> Self {
        Self {
            area,
            byte,
            bit: None,
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.area, self.byte)?;
        if let Some(bit) = self.bit {
            write!(f, ".{bit}")?;
        }
        Ok(())
    }
}

/// Why an address string could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("address is empty")]
    Empty,
    #[error("address must start with an area letter A-Z, found {0:?}")]
    BadArea(char),
    #[error("address has no valid byte number")]
    BadByte,
    #[error("bit number must be 0-7")]
    BadBit,
}

impl FromStr for Address {
    type Err = AddressError;

    /// Parse `X1008.4`, `X0051.0` (zero-padded) or `R190`. Surrounding spaces are ignored.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let mut chars = s.chars();
        let letter = chars.next().ok_or(AddressError::Empty)?;
        let area = Area::new(letter).ok_or(AddressError::BadArea(letter))?;
        let rest = chars.as_str();

        let (byte_str, bit_str) = match rest.split_once('.') {
            Some((b, bit)) => (b, Some(bit)),
            None => (rest, None),
        };
        if byte_str.is_empty() || !byte_str.bytes().all(|c| c.is_ascii_digit()) {
            return Err(AddressError::BadByte);
        }
        let byte = byte_str.parse().map_err(|_| AddressError::BadByte)?;

        let bit = match bit_str {
            None => None,
            Some(b) if b.len() == 1 => match b.as_bytes()[0] {
                c @ b'0'..=b'7' => Some(c - b'0'),
                _ => return Err(AddressError::BadBit),
            },
            Some(_) => return Err(AddressError::BadBit),
        };
        Ok(Self { area, byte, bit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(c: char) -> Area {
        Area::new(c).unwrap()
    }

    #[test]
    fn parses_bit_and_byte_addresses() {
        assert_eq!("X1008.4".parse(), Ok(Address::bit(area('X'), 1008, 4)));
        assert_eq!("X0051.0".parse(), Ok(Address::bit(area('X'), 51, 0)));
        assert_eq!("R0190".parse(), Ok(Address::byte(area('R'), 190)));
        assert_eq!(" G8.4 ".parse(), Ok(Address::bit(area('G'), 8, 4)));
    }

    #[test]
    fn display_is_unpadded() {
        assert_eq!("X0051.0".parse::<Address>().unwrap().to_string(), "X51.0");
        assert_eq!("R0190".parse::<Address>().unwrap().to_string(), "R190");
    }

    #[test]
    fn rejects_bad_addresses() {
        assert_eq!("".parse::<Address>(), Err(AddressError::Empty));
        assert_eq!("x1.0".parse::<Address>(), Err(AddressError::BadArea('x')));
        assert_eq!("X".parse::<Address>(), Err(AddressError::BadByte));
        assert_eq!("X1a.0".parse::<Address>(), Err(AddressError::BadByte));
        assert_eq!("X1.8".parse::<Address>(), Err(AddressError::BadBit));
        assert_eq!("X1.".parse::<Address>(), Err(AddressError::BadBit));
        assert_eq!("X1.10".parse::<Address>(), Err(AddressError::BadBit));
    }

    #[test]
    fn orders_by_area_then_byte_then_bit() {
        let mut v: Vec<Address> = ["R1.0", "G5.0", "R0", "R0.7", "G5.1"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        v.sort();
        let s: Vec<String> = v.iter().map(Address::to_string).collect();
        assert_eq!(s, ["G5.0", "G5.1", "R0", "R0.7", "R1.0"]);
    }
}
