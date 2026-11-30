//! Ladder programs as boolean stack-machine instructions grouped into nets.
//!
//! The model follows the instruction list (as stored in PLC memory), not
//! the drawing: a net is a sequence of loads, series/parallel combinations
//! and outputs. Mnemonics are left to the format crates.

use std::collections::HashMap;

use crate::{Address, Message, Symbol};

/// A program: descriptive fields, symbols and nets in execution order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Program {
    /// Title data and similar labelled fields, in display order.
    pub info: Vec<InfoField>,
    pub symbols: Vec<Symbol>,
    /// Messages raised by bits, in bit order.
    pub messages: Vec<Message>,
    pub nets: Vec<Net>,
}

impl Program {
    /// Index from address to its entry in [`Program::symbols`].
    pub fn symbol_index(&self) -> HashMap<Address, usize> {
        self.symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (s.address, i))
            .collect()
    }

    /// Total number of steps.
    pub fn steps(&self) -> u32 {
        self.nets.iter().map(Net::steps).sum()
    }
}

/// A labelled descriptive field, e.g. "Machine tool builder".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoField {
    pub label: String,
    pub value: String,
}

/// One net (rung).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    /// 1-based net number.
    pub number: u32,
    pub instructions: Vec<Instruction>,
}

impl Net {
    /// Step number of the first instruction.
    pub fn first_step(&self) -> Option<u32> {
        self.instructions.first().map(|i| i.step)
    }

    /// Number of steps the net occupies.
    pub fn steps(&self) -> u32 {
        self.instructions.iter().map(Instruction::steps).sum()
    }
}

/// One instruction with its position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// Program step number of the instruction (1-based).
    pub step: u32,
    /// Byte offset of the instruction in the source image.
    pub offset: usize,
    pub op: Op,
}

impl Instruction {
    /// Steps occupied: one for the instruction and one per parameter.
    pub fn steps(&self) -> u32 {
        match &self.op {
            Op::Function(f) => 1 + f.params.len() as u32,
            _ => 1,
        }
    }
}

/// A bit operand, possibly inverted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitOperand {
    pub address: Address,
    pub negated: bool,
}

/// Instruction operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Start a new logic line with a contact.
    Load(BitOperand),
    /// Push the current result and start a new logic line with a contact.
    LoadPush(BitOperand),
    /// Contact in series with the current result.
    And(BitOperand),
    /// Contact in parallel with the current result.
    Or(BitOperand),
    /// Pop a block and combine it in series with the current result.
    AndBlock,
    /// Pop a block and combine it in parallel with the current result.
    OrBlock,
    /// Write the current result to a coil (inverted if negated).
    Out(BitOperand),
    /// Set a bit when the current result is 1; it stays set.
    Set(BitOperand),
    /// Reset a bit when the current result is 1.
    Reset(BitOperand),
    /// Functional instruction (timer, arithmetic, jump, …).
    Function(FunctionCall),
}

/// A functional instruction and its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionCall {
    /// Format-specific function number, e.g. 36.
    pub number: u16,
    /// Format-specific name, e.g. `ADDB`.
    pub name: String,
    /// Parameters, one step each.
    pub params: Vec<Param>,
    /// Extra stored words that are not parameters (e.g. jump distances).
    pub hidden: Vec<u32>,
}

/// A functional-instruction parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Param {
    /// A number shown in decimal (timer number, count).
    Number(u32),
    /// A code word shown in hex (format specification, bit mask).
    Hex(u16),
    /// A data address.
    Address(Address),
    /// A constant value.
    Constant(i32),
}
