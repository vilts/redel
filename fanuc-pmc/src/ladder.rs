//! RB2 ladder code: instruction tables, decoder and net splitter.
//!
//! The ladder is a flat stream of little-endian u16 words. A basic
//! instruction is an opcode word and an operand word (a bit address, or 0
//! for stack operations). A functional instruction is `0x8000`, its
//! function (SUB) number and its parameter words, laid out per
//! [`FunctionDef`]. Step numbers count one per instruction plus one per
//! parameter, whatever the width.

use redel_core::{BitOperand, Coil, FunctionCall, Instruction, Net, Op, Param, Program};

use crate::Error;
use crate::address_map::{AddressMap, RB2};
use crate::header::Header;
use crate::le::u16_at;

/// Word introducing a functional instruction.
pub const SUB_OPCODE: u16 = 0x8000;

/// What a basic opcode does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Load,
    LoadPush,
    And,
    Or,
    Out,
    Set,
    Reset,
    AndBlock,
    OrBlock,
    /// A functional instruction without parameters stored as a basic opcode.
    Function(u16),
}

/// One basic opcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcodeDef {
    pub code: u16,
    pub mnemonic: &'static str,
    pub kind: OpKind,
    pub negated: bool,
}

const fn opcode(code: u16, mnemonic: &'static str, kind: OpKind, negated: bool) -> OpcodeDef {
    OpcodeDef {
        code,
        mnemonic,
        kind,
        negated,
    }
}

/// RB2 basic opcodes. All verified against the reference printout: every
/// net decodes to the printed contacts, coils and steps.
pub const RB2_OPCODES: &[OpcodeDef] = &[
    opcode(0x0008, "RD", OpKind::Load, false),
    opcode(0x0208, "RD.NOT", OpKind::Load, true),
    opcode(0x0068, "RD.STK", OpKind::LoadPush, false),
    opcode(0x0268, "RD.NOT.STK", OpKind::LoadPush, true),
    opcode(0x3108, "AND", OpKind::And, false),
    opcode(0x3308, "AND.NOT", OpKind::And, true),
    opcode(0x0908, "OR", OpKind::Or, false),
    opcode(0x0B08, "OR.NOT", OpKind::Or, true),
    opcode(0x0198, "WRT", OpKind::Out, false),
    opcode(0x2140, "AND.STK", OpKind::AndBlock, false),
    opcode(0x1940, "OR.STK", OpKind::OrBlock, false),
    // JMPE (SUB 30) is stored as an opcode with operand 0, not in SUB form.
    opcode(0xFC00, "JMPE", OpKind::Function(30), false),
];

/// Layout of one functional-instruction parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    /// One word, a number shown in decimal (timer number, count).
    Number,
    /// One word, a code shown in hex (format specification, bit mask).
    Hex,
    /// One word, a byte address.
    Address,
    /// Two words, a signed 32-bit constant.
    Constant,
    /// Two words: a constant, or a byte address plus a zero word when the
    /// first parameter (the format word) has 1 as its top hex digit.
    ConstantOrAddress,
    /// As [`Self::ConstantOrAddress`], but an address when the given bit
    /// of the format word is set (COMP, COIN, the EQB…LED comparisons).
    ConstantOrAddressBit(u8),
}

impl ParamKind {
    fn words(self) -> usize {
        match self {
            Self::Constant | Self::ConstantOrAddress | Self::ConstantOrAddressBit(_) => 2,
            _ => 1,
        }
    }
}

/// One functional instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionDef {
    pub number: u16,
    pub name: &'static str,
    pub params: &'static [ParamKind],
    /// Words after the parameters that are not steps (e.g. jump distance).
    pub hidden_words: usize,
}

const fn func(number: u16, name: &'static str, params: &'static [ParamKind]) -> FunctionDef {
    FunctionDef {
        number,
        name,
        params,
        hidden_words: 0,
    }
}

use ParamKind::{Address as Adr, Constant as Con, ConstantOrAddress as CoA, Hex, Number as Num};

/// RB2 functional instructions seen in the reference program. Numbers,
/// names and layouts are verified: each SUB in the ROM lines up with a
/// printed SUB box, parameter by parameter.
pub const RB2_FUNCTIONS: &[FunctionDef] = &[
    func(1, "END1", &[]),
    func(2, "END2", &[]),
    func(3, "TMR", &[Num]),
    func(8, "MOVE", &[Hex, Hex, Adr, Adr]),
    FunctionDef {
        number: 10,
        name: "JMP",
        params: &[Num],
        // A word distance to the matching JMPE, then two zero words.
        hidden_words: 3,
    },
    func(24, "TMRB", &[Num, Con]),
    func(25, "DECB", &[Hex, Adr, Con, Adr]),
    func(30, "JMPE", &[]),
    func(32, "COMPB", &[Hex, CoA, Adr]),
    func(35, "XMOVB", &[Hex, Adr, Adr, Adr, Adr]),
    func(36, "ADDB", &[Hex, Adr, CoA, Adr]),
    func(37, "SUBB", &[Hex, Adr, CoA, Adr]),
    func(38, "MULB", &[Hex, Adr, CoA, Adr]),
    func(39, "DIVB", &[Hex, Adr, CoA, Adr]),
    func(41, "DISPB", &[Num]),
    func(51, "WINDR", &[Adr]),
];

/// Instruction tables and address map for one PMC type.
#[derive(Debug, Clone, Copy)]
pub struct Tables {
    pub opcodes: &'static [OpcodeDef],
    pub functions: &'static [FunctionDef],
    pub map: AddressMap,
}

/// PMC-RB2 tables.
pub const RB2_TABLES: Tables = Tables {
    opcodes: RB2_OPCODES,
    functions: RB2_FUNCTIONS,
    map: RB2,
};

impl Tables {
    pub fn opcode(&self, code: u16) -> Option<&'static OpcodeDef> {
        self.opcodes.iter().find(|o| o.code == code)
    }

    pub fn function(&self, number: u16) -> Option<&'static FunctionDef> {
        self.functions.iter().find(|f| f.number == number)
    }
}

/// Decode the ladder section of an RB2 image into nets. Only
/// [`Program::nets`] is filled; see [`crate::rom::load`] for the rest.
pub fn decode(image: &[u8], header: &Header) -> Result<Program, Error> {
    let instructions = decode_instructions(image, header.ladder.clone(), &RB2_TABLES)?;
    Ok(Program {
        nets: split_nets(instructions),
        ..Program::default()
    })
}

/// Decode a word stream into instructions with step numbers starting at 1.
pub fn decode_instructions(
    image: &[u8],
    range: std::ops::Range<usize>,
    tables: &Tables,
) -> Result<Vec<Instruction>, Error> {
    let mut out = Vec::new();
    let mut offset = range.start;
    let mut step = 1;
    while offset < range.end {
        let bad = |message: String| Error::BadInstruction { offset, message };
        let word = |at: usize| -> Result<u16, Error> {
            if at + 2 > range.end {
                return Err(Error::BadInstruction {
                    offset,
                    message: "instruction runs past the end of the ladder".into(),
                });
            }
            u16_at(image, at)
        };

        let code = word(offset)?;
        let (op, len) = if code == SUB_OPCODE {
            let number = word(offset + 2)?;
            let def = tables
                .function(number)
                .ok_or_else(|| bad(format!("unknown functional instruction SUB {number}")))?;
            decode_function(def, offset + 4, &word, &tables.map).map_err(bad)?
        } else {
            let def = tables
                .opcode(code)
                .ok_or_else(|| bad(format!("unknown opcode {code:#06x}")))?;
            let operand = word(offset + 2)?;
            (decode_basic(def, operand, tables).map_err(bad)?, 4)
        };

        let instruction = Instruction { step, offset, op };
        step += instruction.steps();
        out.push(instruction);
        offset += len;
    }
    Ok(out)
}

fn decode_basic(def: &OpcodeDef, operand: u16, tables: &Tables) -> Result<Op, String> {
    let bit = || {
        let address = tables
            .map
            .decode_bit_address(operand)
            .ok_or_else(|| format!("operand {operand:#06x} is outside the address map"))?;
        Ok::<_, String>(BitOperand {
            address,
            negated: def.negated,
        })
    };
    let no_operand = || {
        if operand == 0 {
            Ok(())
        } else {
            Err(format!(
                "{} with operand {operand:#06x}, expected 0",
                def.mnemonic
            ))
        }
    };
    Ok(match def.kind {
        OpKind::Load => Op::Load(bit()?),
        OpKind::LoadPush => Op::LoadPush(bit()?),
        OpKind::And => Op::And(bit()?),
        OpKind::Or => Op::Or(bit()?),
        OpKind::Out => Op::Out(bit()?),
        OpKind::Set => Op::Set(bit()?),
        OpKind::Reset => Op::Reset(bit()?),
        OpKind::AndBlock => {
            no_operand()?;
            Op::AndBlock
        }
        OpKind::OrBlock => {
            no_operand()?;
            Op::OrBlock
        }
        OpKind::Function(number) => {
            no_operand()?;
            let name = tables
                .function(number)
                .map_or(def.mnemonic, |f| f.name)
                .to_string();
            Op::Function(FunctionCall {
                number,
                name,
                params: Vec::new(),
                hidden: Vec::new(),
            })
        }
    })
}

/// Decode SUB parameters starting at `at`. Returns the op and total length in bytes.
fn decode_function(
    def: &FunctionDef,
    mut at: usize,
    word: &dyn Fn(usize) -> Result<u16, Error>,
    map: &AddressMap,
) -> Result<(Op, usize), String> {
    let start = at - 4;
    let word = |at: usize| word(at).map_err(|e| e.to_string());
    let address = |w: u16| {
        map.decode_byte_address(w)
            .map(Param::Address)
            .ok_or_else(|| format!("address {w:#06x} is outside the address map"))
    };

    let mut params = Vec::with_capacity(def.params.len());
    let mut format: Option<u16> = None;
    for (i, kind) in def.params.iter().enumerate() {
        let w = word(at)?;
        let param = match kind {
            ParamKind::Number => Param::Number(u32::from(w)),
            ParamKind::Hex => Param::Hex(w),
            ParamKind::Address => address(w)?,
            ParamKind::Constant
            | ParamKind::ConstantOrAddress
            | ParamKind::ConstantOrAddressBit(_) => {
                let high = word(at + 2)?;
                let is_address = match *kind {
                    ParamKind::ConstantOrAddress => format.is_some_and(|f| f >> 12 == 1),
                    ParamKind::ConstantOrAddressBit(b) => format.is_some_and(|f| f >> b & 1 == 1),
                    _ => false,
                };
                if is_address {
                    if high != 0 {
                        return Err(format!(
                            "{} parameter {}: address {w:#06x} with non-zero high word {high:#06x}",
                            def.name,
                            i + 1
                        ));
                    }
                    address(w)?
                } else {
                    Param::Constant((u32::from(high) << 16 | u32::from(w)) as i32)
                }
            }
        };
        if i == 0 {
            format = Some(w);
        }
        params.push(param);
        at += 2 * kind.words();
    }

    let hidden = (0..def.hidden_words)
        .map(|k| word(at + 2 * k).map(u32::from))
        .collect::<Result<Vec<_>, _>>()?;
    at += 2 * def.hidden_words;

    let op = Op::Function(FunctionCall {
        number: def.number,
        name: def.name.to_string(),
        params,
        hidden,
    });
    Ok((op, at - start))
}

/// Group instructions into nets.
///
/// A net ends with its outputs: a new net starts at the first instruction
/// that is not a coil after a coil or a functional instruction.
pub fn split_nets(instructions: Vec<Instruction>) -> Vec<Net> {
    let mut nets: Vec<Net> = Vec::new();
    let mut current: Vec<Instruction> = Vec::new();
    for ins in instructions {
        let ends_net = current
            .last()
            .is_some_and(|last| Coil::of(&last.op).is_some() || matches!(last.op, Op::Function(_)));
        if ends_net && Coil::of(&ins.op).is_none() {
            nets.push(Net {
                number: nets.len() as u32 + 1,
                instructions: std::mem::take(&mut current),
            });
        }
        current.push(ins);
    }
    if !current.is_empty() {
        nets.push(Net {
            number: nets.len() as u32 + 1,
            instructions: current,
        });
    }
    nets
}

/// The numbered resource a functional instruction uses, for the
/// cross-reference: the timer of TMR and TMRB. Verified: these are the
/// only function entries in the reference printout's cross reference.
pub fn numbered_resource(f: &FunctionCall) -> Option<(String, u32)> {
    match (f.number, f.params.first()) {
        (3 | 24, Some(Param::Number(n))) => Some((f.name.clone(), *n)),
        _ => None,
    }
}

/// Mnemonic listing line, e.g. `RD.NOT X1008.4` or `SUB36 ADDB 0001 D100 …`.
pub fn mnemonic(op: &Op, tables: &Tables) -> String {
    let bit = |code_kind: OpKind, b: &BitOperand| {
        let m = tables
            .opcodes
            .iter()
            .find(|o| o.kind == code_kind && o.negated == b.negated)
            .map_or("?", |o| o.mnemonic);
        format!("{m} {}", b.address)
    };
    match op {
        Op::Load(b) => bit(OpKind::Load, b),
        Op::LoadPush(b) => bit(OpKind::LoadPush, b),
        Op::And(b) => bit(OpKind::And, b),
        Op::Or(b) => bit(OpKind::Or, b),
        Op::Out(b) => bit(OpKind::Out, b),
        Op::Set(b) => bit(OpKind::Set, b),
        Op::Reset(b) => bit(OpKind::Reset, b),
        Op::AndBlock => "AND.STK".into(),
        Op::OrBlock => "OR.STK".into(),
        Op::Function(f) => {
            let mut s = format!("SUB{} {}", f.number, f.name);
            for p in &f.params {
                s.push(' ');
                s.push_str(&format_param(p));
            }
            s
        }
    }
}

/// A parameter as FAPT-style printouts show it: numbers as 4 decimal
/// digits, codes as 4 hex digits, constants as a sign and 10 digits.
pub fn format_param(p: &Param) -> String {
    match p {
        Param::Number(n) => format!("{n:04}"),
        Param::Hex(h) => format!("{h:04X}"),
        Param::Address(a) => a.to_string(),
        Param::Constant(c) if *c < 0 => format!("-{:010}", c.unsigned_abs()),
        Param::Constant(c) => format!("{c:010}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(ws: &[u16]) -> Vec<u8> {
        ws.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    fn decode_words(ws: &[u16]) -> Result<Vec<Instruction>, Error> {
        let img = words(ws);
        decode_instructions(&img, 0..img.len(), &RB2_TABLES)
    }

    fn listing(ws: &[u16]) -> Vec<String> {
        decode_words(ws)
            .unwrap()
            .iter()
            .map(|i| format!("{} {}", i.step, mnemonic(&i.op, &RB2_TABLES)))
            .collect()
    }

    #[test]
    fn decodes_basic_instructions_and_steps() {
        // Net 1 of the format notes.
        let l = listing(&[
            0x0208, 0x3244, 0x3108, 0x3505, 0x0908, 0x34D0, 0x0198, 0x34D0,
        ]);
        assert_eq!(
            l,
            ["1 RD.NOT X1008.4", "2 AND R6.5", "3 OR R0.0", "4 WRT R0.0"]
        );
    }

    #[test]
    fn decodes_stack_operations() {
        let l = listing(&[
            0x0008, 0x34D0, 0x0268, 0x34D1, 0x2140, 0, 0x0068, 0x34D2, 0x1940, 0, 0x0198, 0x34D3,
        ]);
        assert_eq!(
            l,
            [
                "1 RD R0.0",
                "2 RD.NOT.STK R0.1",
                "3 AND.STK",
                "4 RD.STK R0.2",
                "5 OR.STK",
                "6 WRT R0.3"
            ]
        );
    }

    #[test]
    fn sub_parameters_and_step_count() {
        // ADDB with constant, then COMPB with an address in the constant slot.
        let l = listing(&[
            0x8000, 36, 0x0001, 0x0E18, 0x0001, 0x0000, 0x0E18, // ADDB
            0x8000, 32, 0x1001, 0x105C, 0x0000, 0x1048, // COMPB
            0x8000, 37, 0x0002, 0x06CC, 0xFFF6, 0xFFFF, 0x06CA, // SUBB, -10
        ]);
        assert_eq!(
            l,
            [
                "1 SUB36 ADDB 0001 D100 0000000001 D100",
                "6 SUB32 COMPB 1001 D680 D660",
                "10 SUB37 SUBB 0002 R50 -0000000010 R48"
            ]
        );
    }

    #[test]
    fn jmp_hidden_words_and_jmpe_opcode() {
        let ins = decode_words(&[0x8000, 10, 0, 0x003D, 0, 0, 0xFC00, 0, 0x8000, 2]).unwrap();
        let l: Vec<String> = ins
            .iter()
            .map(|i| format!("{} {}", i.step, mnemonic(&i.op, &RB2_TABLES)))
            .collect();
        assert_eq!(l, ["1 SUB10 JMP 0000", "3 SUB30 JMPE", "4 SUB2 END2"]);
        let Op::Function(jmp) = &ins[0].op else {
            panic!()
        };
        assert_eq!(jmp.hidden, [0x003D, 0, 0]);
        assert_eq!(ins[1].offset, 12);
    }

    #[test]
    fn decode_errors_name_the_offset() {
        let err = decode_words(&[0x0008, 0x34D0, 0x1234, 0]).unwrap_err();
        assert_eq!(
            err,
            Error::BadInstruction {
                offset: 4,
                message: "unknown opcode 0x1234".into()
            }
        );
        let err = decode_words(&[0x8000, 99]).unwrap_err();
        assert!(err.to_string().contains("SUB 99"), "{err}");
        let err = decode_words(&[0x8000, 36, 0x0001]).unwrap_err();
        assert!(err.to_string().contains("past the end"), "{err}");
        let err = decode_words(&[0x1940, 5]).unwrap_err();
        assert!(err.to_string().contains("expected 0"), "{err}");
    }

    #[test]
    fn nets_split_after_outputs() {
        let ins = decode_words(&[
            0x0008, 0x34D0, 0x0198, 0x0044, 0x0198, 0x0844, // net 1: two coils
            0x0008, 0x34E7, 0x0068, 0xEA0F, // net 2: SUB with two inputs
            0x8000, 3, 9, 0x0198, 0x34FF, //            and a coil after it
            0xFC00, 0, // net 3: JMPE alone
            0x8000, 2, // net 4: END2
        ])
        .unwrap();
        let nets = split_nets(ins);
        let shape: Vec<(u32, Option<u32>, usize)> = nets
            .iter()
            .map(|n| (n.number, n.first_step(), n.instructions.len()))
            .collect();
        assert_eq!(
            shape,
            [
                (1, Some(1), 3),
                (2, Some(4), 4),
                (3, Some(9), 1),
                (4, Some(10), 1)
            ]
        );
    }
}
