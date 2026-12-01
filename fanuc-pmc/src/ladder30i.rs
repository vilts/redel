//! 30i-series ladder code (memory-card saves; seen on a 31i-A, PMC 40A2,
//! and a 0i-TF).
//!
//! The ladder is a stream of little-endian u32 words.
//!
//! - **Basic instruction**: one word. The top byte (bit 0 masked off) is
//!   the opcode, the rest is a 32-bit address as in the symbol table
//!   ([`series30i::decode_address`]); bit 0 of the top byte is bit 24 of
//!   the address. Stack operations have address 0.
//! - **Functional instruction**: a header word with bit 31 set: the
//!   function (SUB) number in the low 16 bits and, unless bit 30 is set,
//!   the instruction's length in words (header included) in bits 16–23.
//!   With bit 30 set, bits 16–23 hold something else and the length
//!   follows from the function. Each parameter is one word.
//!
//! The opcodes were read off the reference program: its rungs only make
//! sense with this table (self-holding circuits, an always-on bit, set and
//! reset pairs), and every word of the code falls on an instruction
//! boundary. See `docs/31i-pmc-format.md`.

use redel_core::{BitOperand, FunctionCall, Instruction, Op, Param, Program};

use crate::Error;
use crate::address_map::RB2;
use crate::header::Header;
use crate::ladder::{FunctionDef, OpKind, OpcodeDef, ParamKind, Tables, split_nets};
use crate::le::u32_at;
use crate::series30i::decode_address;

const fn opcode(code: u16, mnemonic: &'static str, kind: OpKind, negated: bool) -> OpcodeDef {
    OpcodeDef {
        code,
        mnemonic,
        kind,
        negated,
    }
}

/// Basic opcodes (top byte of the word, bit 0 clear).
pub const SERIES30I_OPCODES: &[OpcodeDef] = &[
    opcode(0x04, "RD", OpKind::Load, false),
    opcode(0x08, "RD.NOT", OpKind::Load, true),
    opcode(0x0C, "RD.STK", OpKind::LoadPush, false),
    opcode(0x10, "RD.NOT.STK", OpKind::LoadPush, true),
    opcode(0x14, "AND", OpKind::And, false),
    opcode(0x18, "AND.NOT", OpKind::And, true),
    opcode(0x1C, "AND.STK", OpKind::AndBlock, false),
    opcode(0x20, "OR", OpKind::Or, false),
    opcode(0x24, "OR.NOT", OpKind::Or, true),
    opcode(0x28, "OR.STK", OpKind::OrBlock, false),
    opcode(0x38, "WRT", OpKind::Out, false),
    opcode(0x3C, "WRT.NOT", OpKind::Out, true),
    opcode(0x40, "SET", OpKind::Set, false),
    opcode(0x44, "RST", OpKind::Reset, false),
];

const fn func(number: u16, name: &'static str, params: &'static [ParamKind]) -> FunctionDef {
    FunctionDef {
        number,
        name,
        params,
        hidden_words: 0,
    }
}

use ParamKind::{
    Address as Adr, Constant as Con, ConstantOrAddress as CoA, ConstantOrAddressBit as CoAB, Hex,
    Number as Num,
};

/// Comparison layout (EQB … LED): format, data 1, data 2. Format bit 0
/// makes data 1 an address, bit 4 data 2.
const COMPARE: &[ParamKind] = &[Hex, CoAB(0), CoAB(4)];

/// Functional instructions seen in the reference programs (31i-A and
/// 0i-F). The layouts fit every occurrence (length and parameter kinds);
/// the names follow the usual SUB numbering, which matches RB2 where both
/// have the function. The comparisons 200–217 share one layout; only EQB
/// and GTW have been seen.
pub const SERIES30I_FUNCTIONS: &[FunctionDef] = &[
    func(1, "END1", &[]),
    func(2, "END2", &[]),
    func(3, "TMR", &[Num]),
    func(5, "CTR", &[Num]),
    func(8, "MOVE", &[Hex, Hex, Adr, Adr]),
    func(9, "COM", &[]),
    FunctionDef {
        number: 10,
        name: "JMP",
        params: &[Num],
        // Word distance to the matching JMPE.
        hidden_words: 1,
    },
    func(11, "PARI", &[Adr]),
    func(14, "DCNV", &[Adr, Adr]),
    // Format 1 makes the reference value an address.
    func(15, "COMP", &[Hex, CoAB(0), Adr]),
    func(16, "COIN", &[Hex, CoAB(0), Adr]),
    func(18, "XMOV", &[Num, Adr, Adr, Adr]),
    func(23, "NUME", &[Con, Adr]),
    func(24, "TMRB", &[Num, Con]),
    func(25, "DECB", &[Hex, Adr, Con, Adr]),
    // The conversion table follows inline: size × (format) bytes.
    func(27, "CODB", &[Hex, Num, Adr, Adr]),
    func(29, "COME", &[]),
    func(30, "JMPE", &[]),
    func(32, "COMPB", &[Hex, CoA, Adr]),
    func(35, "XMOVB", &[Hex, Adr, Adr, Adr, Adr]),
    func(36, "ADDB", &[Hex, Adr, CoA, Adr]),
    func(37, "SUBB", &[Hex, Adr, CoA, Adr]),
    func(38, "MULB", &[Hex, Adr, CoA, Adr]),
    func(39, "DIVB", &[Hex, Adr, CoA, Adr]),
    func(40, "NUMEB", &[Hex, Con, Adr]),
    func(41, "DISPB", &[Num]),
    func(42, "EXIN", &[Adr]),
    func(43, "MOVB", &[Adr, Adr]),
    func(44, "MOVW", &[Adr, Adr]),
    func(45, "MOVN", &[Num, Adr, Adr]),
    func(47, "MOVD", &[Adr, Adr]),
    func(51, "WINDR", &[Adr]),
    func(52, "WINDW", &[Adr]),
    func(54, "TMRC", &[Hex, Adr, Adr]),
    func(56, "CTRB", &[Num, Con]),
    func(57, "DIFU", &[Num]),
    func(58, "DIFD", &[Num]),
    func(61, "OR", &[Hex, Adr, CoA, Adr]),
    func(64, "END", &[]),
    FunctionDef {
        number: 65,
        name: "CALL",
        params: &[Adr],
        // Word offset of the subprogram.
        hidden_words: 1,
    },
    FunctionDef {
        number: 66,
        name: "CALLU",
        params: &[Adr],
        // Word offset of the subprogram.
        hidden_words: 1,
    },
    func(71, "SP", &[Adr]),
    func(72, "SPE", &[]),
    func(77, "TMRBF", &[Num, Con]),
    func(200, "EQB", COMPARE),
    func(201, "EQW", COMPARE),
    func(202, "EQD", COMPARE),
    func(203, "NEB", COMPARE),
    func(204, "NEW", COMPARE),
    func(205, "NED", COMPARE),
    func(206, "GTB", COMPARE),
    func(207, "GTW", COMPARE),
    func(208, "GTD", COMPARE),
    func(209, "LTB", COMPARE),
    func(210, "LTW", COMPARE),
    func(211, "LTD", COMPARE),
    func(212, "GEB", COMPARE),
    func(213, "GEW", COMPARE),
    func(214, "GED", COMPARE),
    func(215, "LEB", COMPARE),
    func(216, "LEW", COMPARE),
    func(217, "LED", COMPARE),
];

/// SUB number of CODB, whose conversion table follows the parameters.
const CODB: u16 = 27;

/// 30i-series tables. `map` is not used: addresses decode through
/// [`decode_address`].
pub const SERIES30I_TABLES: Tables = Tables {
    opcodes: SERIES30I_OPCODES,
    functions: SERIES30I_FUNCTIONS,
    map: RB2,
};

const SUB_FLAG: u32 = 1 << 31;
const FIXED_LENGTH_FLAG: u32 = 1 << 30;

/// Decode the ladder of a 30i-series image into nets.
pub fn decode(image: &[u8], header: &Header) -> Result<Program, Error> {
    let instructions = decode_instructions(image, header.ladder.clone())?;
    Ok(Program {
        nets: split_nets(instructions),
        ..Program::default()
    })
}

/// Decode a word stream into instructions with step numbers starting at 1.
pub fn decode_instructions(
    image: &[u8],
    range: std::ops::Range<usize>,
) -> Result<Vec<Instruction>, Error> {
    let tables = &SERIES30I_TABLES;
    let mut out = Vec::new();
    let mut offset = range.start;
    let mut step = 1;
    while offset < range.end {
        let bad = |message: String| Error::BadInstruction { offset, message };
        if offset + 4 > range.end {
            return Err(bad("instruction runs past the end of the ladder".into()));
        }
        let word = u32_at(image, offset)?;
        let (op, words) = if word & SUB_FLAG != 0 {
            let number = (word & 0xFFFF) as u16;
            let def = tables
                .function(number)
                .ok_or_else(|| bad(format!("unknown functional instruction SUB {number}")))?;
            let words = 1 + def.params.len() + def.hidden_words;
            let stored = ((word >> 16) & 0xFF) as usize;
            if word & FIXED_LENGTH_FLAG == 0 && stored != words {
                return Err(bad(format!(
                    "SUB {number} {} stored as {stored} words, expected {words}",
                    def.name
                )));
            }
            let words = words + table_words(def, image, offset)?;
            if offset + 4 * words > range.end {
                return Err(bad(format!("SUB {number} runs past the end of the ladder")));
            }
            let params: Vec<u32> = (1..words)
                .map(|k| u32_at(image, offset + 4 * k))
                .collect::<Result<_, _>>()?;
            (decode_function(def, &params).map_err(bad)?, words)
        } else {
            let code = (word >> 24) as u16 & 0xFE;
            let def = tables
                .opcode(code)
                .ok_or_else(|| bad(format!("unknown opcode {code:#04x} in {word:#010x}")))?;
            (decode_basic(def, word & 0x01FF_FFFF).map_err(bad)?, 1)
        };
        let instruction = Instruction { step, offset, op };
        step += instruction.steps();
        out.push(instruction);
        offset += 4 * words;
    }
    Ok(out)
}

/// Words of inline data after the stored length: the CODB conversion
/// table, `size` entries of the format's 1, 2 or 4 bytes, where 1-byte
/// entries take 2 bytes, padded to a whole word. They are kept as hidden
/// words.
fn table_words(def: &FunctionDef, image: &[u8], offset: usize) -> Result<usize, Error> {
    if def.number != CODB {
        return Ok(0);
    }
    let format = u32_at(image, offset + 4)? as usize & 0xF;
    let size = u32_at(image, offset + 8)? as usize;
    Ok((format.max(2) * size).div_ceil(4))
}

fn decode_basic(def: &OpcodeDef, raw: u32) -> Result<Op, String> {
    let bit = || {
        decode_address(raw, false)
            .map(|address| BitOperand {
                address,
                negated: def.negated,
            })
            .ok_or_else(|| format!("{} with unknown address {raw:#010x}", def.mnemonic))
    };
    let no_operand = || {
        if raw == 0 {
            Ok(())
        } else {
            Err(format!(
                "{} with operand {raw:#010x}, expected 0",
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
        OpKind::Function(_) => return Err(format!("{} is not a basic opcode", def.mnemonic)),
    })
}

/// Parameters, then hidden words, one word each.
fn decode_function(def: &FunctionDef, words: &[u32]) -> Result<Op, String> {
    let address = |i: usize, w: u32| {
        decode_address(w, true).map(Param::Address).ok_or_else(|| {
            format!(
                "{} parameter {}: unknown address {w:#010x}",
                def.name,
                i + 1
            )
        })
    };
    let format = words.first().copied().unwrap_or(0);
    let mut params = Vec::with_capacity(def.params.len());
    for (i, (kind, &w)) in def.params.iter().zip(words).enumerate() {
        params.push(match kind {
            ParamKind::Number => Param::Number(w),
            ParamKind::Hex => Param::Hex(w as u16),
            ParamKind::Address => address(i, w)?,
            ParamKind::Constant => Param::Constant(w as i32),
            // The format word's top hex digit 1 means an address.
            ParamKind::ConstantOrAddress if (format >> 12) & 0xF == 1 => address(i, w)?,
            ParamKind::ConstantOrAddress => Param::Constant(w as i32),
            ParamKind::ConstantOrAddressBit(b) if format >> b & 1 == 1 => address(i, w)?,
            ParamKind::ConstantOrAddressBit(_) => Param::Constant(w as i32),
        });
    }
    let hidden = words[def.params.len()..].to_vec();
    Ok(Op::Function(FunctionCall {
        number: def.number,
        name: def.name.to_string(),
        params,
        hidden,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::mnemonic;

    fn listing(words: &[u32]) -> Vec<String> {
        let img: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        decode_instructions(&img, 0..img.len())
            .unwrap()
            .iter()
            .map(|i| format!("{} {}", i.step, mnemonic(&i.op, &SERIES30I_TABLES)))
            .collect()
    }

    #[test]
    fn basic_instructions() {
        assert_eq!(
            listing(&[
                0x0420_0008, // RD R1.0
                0x2420_0008, // OR.NOT R1.0
                0x3820_0008, // WRT R1.0
                0x3940_00A0, // WRT G20.0 (bit 24 set by the G/F class)
                0x08D0_101A, // RD.NOT X3.2, through the synchronised copy
                0x0C20_0191, // RD.STK R50.1
                0x1C00_0000, // AND.STK
                0x4020_01E3, // SET R60.3
                0x4420_01E4, // RST R60.4
                0x3D40_00F5, // WRT.NOT G30.5
            ]),
            [
                "1 RD R1.0",
                "2 OR.NOT R1.0",
                "3 WRT R1.0",
                "4 WRT G20.0",
                "5 RD.NOT X3.2",
                "6 RD.STK R50.1",
                "7 AND.STK",
                "8 SET R60.3",
                "9 RST R60.4",
                "10 WRT.NOT G30.5",
            ]
        );
    }

    #[test]
    fn functional_instructions() {
        assert_eq!(
            listing(&[
                0x8003_0018, // TMRB 12, 500 ms
                0x0000_000C,
                0x0000_01F4,
                0x8005_0019, // DECB on F7 through its copy
                0x0000_0002,
                0x0140_3038,
                0x0000_0005,
                0x0020_0140,
                0xA004_0020, // COMPB with an address operand (format 1xxx)
                0x0000_1001,
                0x0020_0060,
                0x0020_0070,
                0xC032_002C, // MOVW: fixed length, bits 16-23 not a count
                0x0020_00F0,
                0x0140_0140,
                0xC380_001E, // JMPE
                0xC302_0047, // SP P3
                0x003C_0018,
            ]),
            [
                "1 SUB24 TMRB 0012 0000000500",
                "4 SUB25 DECB 0002 F7 0000000005 R40",
                "9 SUB32 COMPB 1001 R12 R14",
                "13 SUB44 MOVW R30 G40",
                "16 SUB30 JMPE",
                "17 SUB71 SP P3",
            ]
        );
    }

    #[test]
    fn functional_instructions_0i_f() {
        assert_eq!(
            listing(&[
                0x8003_000E, // DCNV R10 → R12
                0x0020_0050,
                0x0020_0060,
                0x8004_000F, // COMP: format 0, constant reference
                0x0000_0000,
                0x0000_0008,
                0x00A0_0320,
                0x8004_0010, // COIN: format 1, address reference
                0x0000_0001,
                0x00A0_0328,
                0x0020_12E8,
                0x8005_001B, // CODB, 3 one-byte entries stored as 2 bytes
                0x0000_0001,
                0x0000_0003,
                0x0020_0690,
                0x0140_00F0,
                0x003C_0032, // table: 50, 60
                0x0000_0046, // table: 70, padding
                0xC081_00C8, // EQB E910 with a constant
                0x0000_0001,
                0x00C0_1C70,
                0x0000_0004,
                0xC088_00CF, // GTW, both addresses (F through its copy)
                0x0000_0011,
                0x0140_30B0,
                0x0020_0A50,
                0x8003_0042, // CALLU P2
                0x003C_0010,
                0x0000_0B20,
                0x8002_0039, // DIFU 16
                0x0000_0010,
                0x3820_0008, // WRT R1.0
            ]),
            [
                "1 SUB14 DCNV R10 R12",
                "4 SUB15 COMP 0000 0000000008 D100",
                "8 SUB16 COIN 0001 D101 R605",
                "12 SUB27 CODB 0001 0003 R210 G30",
                "17 SUB200 EQB 0001 E910 0000000004",
                "21 SUB207 GTW 0011 F22 R330",
                "25 SUB66 CALLU P2",
                "27 SUB57 DIFU 0016",
                "29 WRT R1.0",
            ]
        );
    }

    #[test]
    fn bad_streams_are_errors() {
        let decode = |words: &[u32]| {
            let img: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            decode_instructions(&img, 0..img.len())
        };
        assert!(decode(&[0x7C20_0000]).is_err(), "unknown opcode");
        assert!(decode(&[0x0450_0000]).is_err(), "unknown address class");
        assert!(
            decode(&[0x8004_0003, 0, 0, 0]).is_err(),
            "wrong stored length"
        );
        assert!(decode(&[0x8002_0003]).is_err(), "runs past the end");
        assert!(decode(&[0x8001_7777]).is_err(), "unknown function");
    }
}
