//! A loaded ROM prepared for display.

use std::collections::HashMap;

use fanuc_pmc::ladder::{RB2_TABLES, mnemonic, numbered_resource};
use fanuc_pmc::rom::{self, Rom};
use redel_core::{Address, CrossReference, Op};

/// One line of the mnemonic listing.
pub enum ListingRow {
    Net {
        number: u32,
    },
    Instruction {
        step: u32,
        text: String,
        /// Bit operand, for the symbol and comment columns.
        operand: Option<Address>,
    },
}

/// A decoded ROM file and its precomputed views.
pub struct Document {
    pub file_name: String,
    pub file_size: usize,
    pub rom: Rom,
    pub listing: Vec<ListingRow>,
    pub xref: CrossReference,
    symbol_of: HashMap<Address, usize>,
}

impl Document {
    /// Decode a file. Errors are already worded for the user.
    pub fn load(file_name: String, bytes: &[u8]) -> Result<Self, String> {
        let rom = rom::load(bytes).map_err(|e| format!("Cannot open {file_name}: {e}"))?;

        let mut listing = Vec::new();
        for net in &rom.program.nets {
            listing.push(ListingRow::Net { number: net.number });
            for ins in &net.instructions {
                let operand = match &ins.op {
                    Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) | Op::Out(b) => {
                        Some(b.address)
                    }
                    _ => None,
                };
                listing.push(ListingRow::Instruction {
                    step: ins.step,
                    text: mnemonic(&ins.op, &RB2_TABLES),
                    operand,
                });
            }
        }

        let symbol_of = rom.program.symbol_index();
        let xref = CrossReference::build(&rom.program, numbered_resource);
        Ok(Self {
            file_name,
            file_size: bytes.len(),
            rom,
            listing,
            xref,
            symbol_of,
        })
    }

    /// Symbol name and comment for an address, if it has an entry.
    pub fn symbol(&self, address: Address) -> Option<&redel_core::Symbol> {
        self.symbol_of
            .get(&address)
            .map(|&i| &self.rom.program.symbols[i])
    }
}
