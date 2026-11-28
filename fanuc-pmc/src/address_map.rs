//! Mapping between PMC memory numbers and printed addresses.
//!
//! The ROM stores an operand as one number into a flat PMC memory map of
//! 0x2000 bytes: a byte number, or for bit operands `byte × 8 + bit`. Each
//! address area (G, F, Y, X, …) occupies a block of that map.
//!
//! The NC→PMC signals (F) and machine inputs (X) appear twice: as the
//! live signals, and as a copy taken when the second program level starts.
//! The symbol table and the first level use the live block; the second
//! level reads the copy. Both decode to the same printed address.

use redel_core::{Address, Area};

/// Which copy of a signal an area block holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// Live signals; used by the symbol table and level 1.
    Live,
    /// Copy synchronised at the start of level 2; read by level 2.
    Level2Copy,
}

/// One address area block in the memory map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaBase {
    pub area: char,
    /// Address number of the first byte, e.g. 1000 for G1000.
    pub first: u32,
    /// Memory byte where the block starts.
    pub base: u16,
    /// Block length in bytes.
    pub size: u16,
    pub block: Block,
}

const fn live(area: char, first: u32, base: u16, size: u16) -> AreaBase {
    AreaBase {
        area,
        first,
        base,
        size,
        block: Block::Live,
    }
}

const fn copy(area: char, first: u32, base: u16, size: u16) -> AreaBase {
    AreaBase {
        area,
        first,
        base,
        size,
        block: Block::Level2Copy,
    }
}

/// End of the memory map: bit numbers are u16, so bytes stop at 0x2000.
pub const MEMORY_END: u32 = 0x2000;

/// PMC-RB2 memory map, for both the symbol table and the ladder code.
///
/// Every base is verified on the reference ROM: all symbol-table entries
/// and all contact/coil operands decode to the addresses in its printout.
/// Sizes of F and X are verified: the four level-2 copies are 256 + 256 +
/// 128 + 64 bytes and fill 0x1D40–0x1FFF exactly. Other sizes are inferred
/// (each block runs to the next one); bytes 0x0500–0x05FF belong to no
/// known area.
pub const RB2: AddressMap = AddressMap::new(&[
    live('G', 0, 0x0000, 0x100),    // size inferred
    live('G', 1000, 0x0100, 0x100), // size inferred
    live('F', 0, 0x0200, 256),      //
    live('F', 1000, 0x0300, 256),   //
    live('Y', 0, 0x0400, 0x80),     // size inferred
    live('X', 0, 0x0480, 128),      //
    live('Y', 1000, 0x0600, 0x40),  // size inferred
    live('X', 1000, 0x0640, 64),    //
    live('A', 0, 0x0680, 0x1A),     // size inferred; 200 message bits need 25
    live('R', 0, 0x069A, 0x6B6),    // size inferred; T and C probably sit in here
    live('K', 0, 0x0D50, 0x64),     // size inferred
    live('D', 0, 0x0DB4, 0xEA8),    // size inferred
    live('R', 9000, 0x1C5C, 0xE4),  // size inferred
    copy('F', 0, 0x1D40, 256),      //
    copy('F', 1000, 0x1E40, 256),   //
    copy('X', 0, 0x1F40, 128),      //
    copy('X', 1000, 0x1FC0, 64),    //
]);

/// A table of area blocks, sorted by `base`, not overlapping.
#[derive(Debug, Clone, Copy)]
pub struct AddressMap {
    areas: &'static [AreaBase],
}

impl AddressMap {
    /// Build a map. The table must be sorted and not overlap (checked in tests).
    pub const fn new(areas: &'static [AreaBase]) -> Self {
        Self { areas }
    }

    pub fn areas(&self) -> &'static [AreaBase] {
        self.areas
    }

    /// Memory byte → (block, address number). `None` outside every block.
    pub fn lookup(&self, byte: u32) -> Option<(&'static AreaBase, u32)> {
        let a = self.areas.iter().find(|a| {
            let base = u32::from(a.base);
            base <= byte && byte < base + u32::from(a.size)
        })?;
        Some((a, a.first + (byte - u32::from(a.base))))
    }

    /// Byte operand → address.
    pub fn decode_byte_address(&self, byte: u16) -> Option<Address> {
        let (a, n) = self.lookup(u32::from(byte))?;
        Some(Address::byte(Area::new(a.area)?, n))
    }

    /// Bit operand (`byte × 8 + bit`) → address.
    pub fn decode_bit_address(&self, bits: u16) -> Option<Address> {
        let (a, n) = self.lookup(u32::from(bits >> 3))?;
        Some(Address::bit(Area::new(a.area)?, n, (bits & 7) as u8))
    }

    /// Address → memory number in the given block: `byte × 8 + bit` for bit
    /// addresses, the byte number otherwise. Areas without a level-2 copy
    /// use their live block for both. `None` if no block holds it.
    pub fn encode(&self, addr: Address, block: Block) -> Option<u16> {
        let find = |want: Block| {
            self.areas.iter().find(|a| {
                a.block == want
                    && a.area == addr.area.letter()
                    && a.first <= addr.byte
                    && addr.byte - a.first < u32::from(a.size)
            })
        };
        let a = find(block).or_else(|| {
            let has_copy = self
                .areas
                .iter()
                .any(|a| a.area == addr.area.letter() && a.block == Block::Level2Copy);
            (block == Block::Level2Copy && !has_copy)
                .then(|| find(Block::Live))
                .flatten()
        })?;
        let byte = u32::from(a.base) + (addr.byte - a.first);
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
    fn table_is_sorted_and_within_memory() {
        let areas = RB2.areas();
        for w in areas.windows(2) {
            assert!(
                u32::from(w[0].base) + u32::from(w[0].size) <= u32::from(w[1].base),
                "{w:?}"
            );
        }
        let last = areas.last().unwrap();
        assert_eq!(u32::from(last.base) + u32::from(last.size), MEMORY_END);
    }

    #[test]
    fn decodes_known_encodings() {
        // Values from docs/rb2-rom-format.md.
        let m = RB2;
        let cases = [
            (0x0044, "G8.4"),
            (0x0844, "G1008.4"),
            (0x1009, "F1.1"),
            (0xEA0F, "F1.7"), // level-2 copy
            (0xEC34, "F70.4"),
            (0x25E6, "X60.6"),
            (0xFBE6, "X60.6"), // level-2 copy
            (0x3244, "X1008.4"),
            (0xFE44, "X1008.4"), // level-2 copy
            (0x34D0, "R0.0"),
            (0xE2E1, "R9000.1"),
            (0x6A88, "K1.0"),
            (0x6DA9, "D1.1"),
        ];
        for (v, s) in cases {
            assert_eq!(m.decode_bit_address(v), Some(a(s)), "{v:#06x}");
        }
        assert_eq!(m.decode_byte_address(0x0758), Some(a("R190")));
        assert_eq!(m.decode_byte_address(0x0A64), Some(a("R970")));
        assert_eq!(m.decode_byte_address(0x1048), Some(a("D660")));
    }

    #[test]
    fn gap_and_out_of_range_decode_to_none() {
        assert_eq!(RB2.decode_byte_address(0x0500), None);
        assert_eq!(RB2.decode_byte_address(0x2000), None);
    }

    #[test]
    fn encode_round_trips_in_both_blocks() {
        let m = RB2;
        for s in [
            "G8.4", "G1008.4", "F1.1", "F1000.0", "X60.6", "X1008.4", "Y1000.0", "A24.7", "R1500",
            "R9000.1", "D1.1",
        ] {
            let addr = a(s);
            for block in [Block::Live, Block::Level2Copy] {
                let v = m.encode(addr, block).unwrap();
                let back = if addr.bit.is_some() {
                    m.decode_bit_address(v)
                } else {
                    m.decode_byte_address(v)
                };
                assert_eq!(back, Some(addr), "{s} {block:?} -> {v:#06x}");
            }
        }
        assert_eq!(m.encode(a("X60.6"), Block::Live), Some(0x25E6));
        assert_eq!(m.encode(a("X60.6"), Block::Level2Copy), Some(0xFBE6));
        assert_eq!(m.encode(a("R0.0"), Block::Level2Copy), Some(0x34D0));
    }

    #[test]
    fn encode_rejects_addresses_outside_their_area() {
        let m = RB2;
        assert_eq!(m.encode(a("G256.0"), Block::Live), None); // would be G1000's bytes
        assert_eq!(m.encode(a("X128.0"), Block::Live), None); // gap 0x500
        assert_eq!(m.encode(a("T0.0"), Block::Live), None); // area not in the map
        assert_eq!(m.encode(a("R9999.0"), Block::Live), None); // past the memory map
    }
}
