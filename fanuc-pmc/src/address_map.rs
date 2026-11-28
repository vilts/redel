//! Mapping between PMC memory byte numbers and printed addresses.
//!
//! The ROM stores an operand as one number into a flat PMC memory map: a
//! byte number, or for bit operands `byte × 8 + bit`. Each address area
//! (G, F, Y, X, …) starts at a base byte in that map. The symbol table and
//! the ladder code use different bases for some areas, so each encoding
//! has its own table.

use redel_core::{Address, Area};

/// One address area in the memory map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaBase {
    pub area: char,
    /// Address number of the first byte, e.g. 1000 for G1000.
    pub first: u32,
    /// Memory byte where the area starts.
    pub base: u16,
}

const fn area(area: char, first: u32, base: u16) -> AreaBase {
    AreaBase { area, first, base }
}

/// RB2 symbol table encoding.
///
/// Bases are verified: every symbol of the reference ROM decodes to the
/// address in its printout. Where an area ends is inferred: each area is
/// taken to run up to the next base, and the last up to [`MEMORY_END`].
pub const RB2_SYMBOL_TABLE: AddressMap = AddressMap::new(&[
    area('G', 0, 0x0000),
    area('G', 1000, 0x0100),
    area('F', 0, 0x0200),
    area('F', 1000, 0x0300),
    area('Y', 0, 0x0400),
    area('X', 0, 0x0480),
    area('Y', 1000, 0x0600),
    area('X', 1000, 0x0640),
    area('A', 0, 0x0680),
    area('R', 0, 0x069A),
    area('K', 0, 0x0D50),
    area('D', 0, 0x0DB4),
    area('R', 9000, 0x1C5C),
]);

/// End of the memory map: bit numbers are u16, so bytes stop at 0x2000.
pub const MEMORY_END: u32 = 0x2000;

/// A table of area bases, sorted by `base`.
#[derive(Debug, Clone, Copy)]
pub struct AddressMap {
    areas: &'static [AreaBase],
}

impl AddressMap {
    /// Build a map. The table must be sorted by `base` (checked in tests).
    pub const fn new(areas: &'static [AreaBase]) -> Self {
        Self { areas }
    }

    pub fn areas(&self) -> &'static [AreaBase] {
        self.areas
    }

    /// Memory byte → (area, address number). `None` below the first base.
    pub fn decode_byte(&self, byte: u32) -> Option<(Area, u32)> {
        if byte >= MEMORY_END {
            return None;
        }
        let a = self
            .areas
            .iter()
            .rev()
            .find(|a| u32::from(a.base) <= byte)?;
        Some((Area::new(a.area)?, a.first + (byte - u32::from(a.base))))
    }

    /// Byte operand → address.
    pub fn decode_byte_address(&self, byte: u16) -> Option<Address> {
        let (area, n) = self.decode_byte(u32::from(byte))?;
        Some(Address::byte(area, n))
    }

    /// Bit operand (`byte × 8 + bit`) → address.
    pub fn decode_bit_address(&self, bits: u16) -> Option<Address> {
        let (area, n) = self.decode_byte(u32::from(bits >> 3))?;
        Some(Address::bit(area, n, (bits & 7) as u8))
    }

    /// Address → memory number: `byte × 8 + bit` for bit addresses, the byte
    /// number otherwise. `None` if no area holds it.
    pub fn encode(&self, addr: Address) -> Option<u16> {
        let letter = addr.area.letter();
        let (i, a) = self
            .areas
            .iter()
            .enumerate()
            .filter(|(_, a)| a.area == letter && a.first <= addr.byte)
            .max_by_key(|(_, a)| a.first)?;
        let byte = u32::from(a.base) + (addr.byte - a.first);
        let end = self
            .areas
            .get(i + 1)
            .map_or(MEMORY_END, |n| u32::from(n.base));
        if byte >= end {
            return None;
        }
        let v = match addr.bit {
            Some(bit) => byte * 8 + u32::from(bit),
            None => byte,
        };
        u16::try_from(v).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Address {
        s.parse().unwrap()
    }

    #[test]
    fn table_is_sorted() {
        let areas = RB2_SYMBOL_TABLE.areas();
        assert!(areas.windows(2).all(|w| w[0].base < w[1].base));
    }

    #[test]
    fn decodes_known_symbol_encodings() {
        // Values from docs/rb2-rom-format.md.
        let m = RB2_SYMBOL_TABLE;
        assert_eq!(m.decode_bit_address(0x0044), Some(a("G8.4")));
        assert_eq!(m.decode_bit_address(0x0844), Some(a("G1008.4")));
        assert_eq!(m.decode_bit_address(0x1009), Some(a("F1.1")));
        assert_eq!(m.decode_bit_address(0x25E6), Some(a("X60.6")));
        assert_eq!(m.decode_bit_address(0x3244), Some(a("X1008.4")));
        assert_eq!(m.decode_bit_address(0x34D0), Some(a("R0.0")));
        assert_eq!(m.decode_bit_address(0xE2E1), Some(a("R9000.1")));
        assert_eq!(m.decode_bit_address(0x6A88), Some(a("K1.0")));
        assert_eq!(m.decode_bit_address(0x6DA9), Some(a("D1.1")));
        assert_eq!(m.decode_byte_address(0x0758), Some(a("R190")));
    }

    #[test]
    fn encode_round_trips() {
        let m = RB2_SYMBOL_TABLE;
        for s in [
            "G8.4", "G1008.4", "F1.1", "X60.6", "Y1000.0", "A24.7", "R1500", "R9000.1", "D1.1",
        ] {
            let addr = a(s);
            let v = m.encode(addr).unwrap();
            let back = if addr.bit.is_some() {
                m.decode_bit_address(v)
            } else {
                m.decode_byte_address(v)
            };
            assert_eq!(back, Some(addr), "{s} -> {v:#06x}");
        }
    }

    #[test]
    fn encode_rejects_addresses_outside_their_area() {
        let m = RB2_SYMBOL_TABLE;
        assert_eq!(m.encode(a("G256.0")), None); // would be G1000's bytes
        assert_eq!(m.encode(a("T0.0")), None); // area not in the map
        assert_eq!(m.encode(a("R9999.0")), None); // past the memory map
    }
}
