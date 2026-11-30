//! A loaded ROM prepared for display.

use std::collections::HashMap;

use fanuc_pmc::ladder::{mnemonic, numbered_resource};
use fanuc_pmc::params::{PmcParams, format_millis};
use fanuc_pmc::rom::{self, Rom};
use redel_core::{Address, CrossReference, FunctionCall, Op, Param, XrefKey};

/// One line of the mnemonic listing.
pub enum ListingRow {
    Net {
        number: u32,
    },
    Instruction {
        /// Number of the net the instruction belongs to.
        net: u32,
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
    /// PMC parameter backup opened alongside, with its file name.
    pub params: Option<(String, PmcParams)>,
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
                    Op::Load(b)
                    | Op::LoadPush(b)
                    | Op::And(b)
                    | Op::Or(b)
                    | Op::Out(b)
                    | Op::Set(b)
                    | Op::Reset(b) => Some(b.address),
                    _ => None,
                };
                listing.push(ListingRow::Instruction {
                    net: net.number,
                    step: ins.step,
                    text: mnemonic(&ins.op, rom.tables()),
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
            params: None,
            symbol_of,
        })
    }

    /// Value of `address` in the parameter backup, as text: a keep relay
    /// bit as 0/1, a T, C, K or D byte address as its stored value.
    pub fn stored_value(&self, address: Address) -> Option<String> {
        let (_, params) = self.params.as_ref()?;
        let area = address.area.letter();
        match address.bit {
            Some(bit) => params
                .bit(area, address.byte, bit)
                .map(|on| u8::from(on).to_string()),
            None => params
                .value(area, address.byte)
                .map(|v| v.value.to_string()),
        }
    }

    /// Preset of timer `n` from the parameter backup, e.g. `1.2 s`.
    pub fn timer_preset(&self, n: u32) -> Option<String> {
        let (_, params) = self.params.as_ref()?;
        params.timer(n).map(|t| format_millis(t.millis()))
    }

    /// Parameter-backup value for parameter `index` of a functional
    /// instruction, as `= …` text to append to it.
    pub fn param_value(&self, call: &FunctionCall, index: usize) -> Option<String> {
        if call.number == 3 && index == 0 {
            let (_, n) = numbered_resource(call)?;
            return self.timer_preset(n).map(|t| format!("= {t}"));
        }
        match call.params.get(index)? {
            Param::Address(a) => self.stored_value(*a).map(|v| format!("= {v}")),
            _ => None,
        }
    }

    /// Value text for a cross-reference key, for tooltips.
    pub fn key_value(&self, key: &XrefKey) -> Option<String> {
        match key {
            XrefKey::Address(a) => self
                .stored_value(*a)
                .map(|v| format!("Parameter backup: {v}")),
            XrefKey::Numbered { name, number } if name == "TMR" => {
                self.timer_preset(*number).map(|t| format!("Preset: {t}"))
            }
            XrefKey::Numbered { .. } => None,
        }
    }

    /// Symbol name and comment for an address, if it has an entry.
    pub fn symbol(&self, address: Address) -> Option<&redel_core::Symbol> {
        self.symbol_of
            .get(&address)
            .map(|&i| &self.rom.program.symbols[i])
    }
}
