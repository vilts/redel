//! Rebuilding a net's logic structure from its stack instructions.
//!
//! Loads, series/parallel contacts and block operations are replayed on a
//! small stack machine. The result is a tree of contacts in series and
//! parallel, the inputs of a functional instruction, and the coils.

use crate::{BitOperand, FunctionCall, Net, Op};

/// Contact logic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Logic {
    Contact(BitOperand),
    /// Left to right.
    Series(Vec<Logic>),
    /// Top to bottom.
    Parallel(Vec<Logic>),
}

impl Logic {
    /// `a` then `b` in series, flattening nested series.
    fn series(a: Logic, b: Logic) -> Logic {
        let mut items = match a {
            Logic::Series(v) => v,
            other => vec![other],
        };
        match b {
            Logic::Series(v) => items.extend(v),
            other => items.push(other),
        }
        Logic::Series(items)
    }

    /// `a` above `b` in parallel, flattening nested parallels.
    fn parallel(a: Logic, b: Logic) -> Logic {
        let mut items = match a {
            Logic::Parallel(v) => v,
            other => vec![other],
        };
        match b {
            Logic::Parallel(v) => items.extend(v),
            other => items.push(other),
        }
        Logic::Parallel(items)
    }

    /// Contacts in drawing order.
    pub fn contacts(&self) -> Vec<BitOperand> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<BitOperand>) {
        match self {
            Logic::Contact(b) => out.push(*b),
            Logic::Series(v) | Logic::Parallel(v) => v.iter().for_each(|l| l.collect(out)),
        }
    }
}

/// How a coil writes its bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoilKind {
    /// Follows the result (`WRT`, or `WRT.NOT` when negated).
    Write,
    /// Latches the bit on (`SET`).
    Set,
    /// Clears the bit (`RST`).
    Reset,
}

/// A coil: the bit it writes and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coil {
    pub bit: BitOperand,
    pub kind: CoilKind,
}

impl Coil {
    /// The coil an output instruction draws, if it is one.
    pub fn of(op: &Op) -> Option<Coil> {
        let (bit, kind) = match op {
            Op::Out(b) => (*b, CoilKind::Write),
            Op::Set(b) => (*b, CoilKind::Set),
            Op::Reset(b) => (*b, CoilKind::Reset),
            _ => return None,
        };
        Some(Coil { bit, kind })
    }
}

/// The structure of one net.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rung {
    /// Input conditions, top to bottom. One for a plain rung; a functional
    /// instruction may take several (e.g. reset and enable), or none.
    pub inputs: Vec<Logic>,
    pub function: Option<FunctionCall>,
    /// Coils driven by the logic (or by the function's output).
    pub coils: Vec<Coil>,
}

/// Why a net could not be turned into a rung.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RungError {
    #[error("step {step}: {message}")]
    Unsupported { step: u32, message: String },
}

impl Rung {
    /// Replay a net's instructions.
    pub fn from_net(net: &Net) -> Result<Rung, RungError> {
        let mut acc: Option<Logic> = None;
        let mut stack: Vec<Logic> = Vec::new();
        let mut rung = Rung {
            inputs: Vec::new(),
            function: None,
            coils: Vec::new(),
        };

        for ins in &net.instructions {
            let fail = |message: &str| RungError::Unsupported {
                step: ins.step,
                message: message.to_string(),
            };
            let after_output = !rung.coils.is_empty() || rung.function.is_some();
            if after_output && Coil::of(&ins.op).is_none() {
                return Err(fail("logic after an output"));
            }
            match &ins.op {
                Op::Load(b) => {
                    if acc.is_some() {
                        return Err(fail("load while a result is pending"));
                    }
                    acc = Some(Logic::Contact(*b));
                }
                Op::LoadPush(b) => {
                    let prev = acc.take().ok_or_else(|| fail("push with nothing loaded"))?;
                    stack.push(prev);
                    acc = Some(Logic::Contact(*b));
                }
                Op::And(b) | Op::Or(b) => {
                    let prev = acc
                        .take()
                        .ok_or_else(|| fail("contact with nothing loaded"))?;
                    let c = Logic::Contact(*b);
                    acc = Some(if matches!(ins.op, Op::And(_)) {
                        Logic::series(prev, c)
                    } else {
                        Logic::parallel(prev, c)
                    });
                }
                Op::AndBlock | Op::OrBlock => {
                    let top = stack.pop().ok_or_else(|| fail("block with empty stack"))?;
                    let cur = acc
                        .take()
                        .ok_or_else(|| fail("block with nothing loaded"))?;
                    acc = Some(if matches!(ins.op, Op::AndBlock) {
                        Logic::series(top, cur)
                    } else {
                        Logic::parallel(top, cur)
                    });
                }
                Op::Out(_) | Op::Set(_) | Op::Reset(_) => {
                    if rung.function.is_none() && rung.inputs.is_empty() {
                        if !stack.is_empty() {
                            return Err(fail("coil with blocks left on the stack"));
                        }
                        let logic = acc.take().ok_or_else(|| fail("coil with nothing loaded"))?;
                        rung.inputs.push(logic);
                    }
                    rung.coils.extend(Coil::of(&ins.op));
                }
                Op::Function(f) => {
                    rung.inputs = std::mem::take(&mut stack);
                    rung.inputs.extend(acc.take());
                    rung.function = Some(f.clone());
                }
            }
        }
        if acc.is_some() || !stack.is_empty() {
            return Err(RungError::Unsupported {
                step: net.first_step().unwrap_or(0),
                message: "net ends without an output".into(),
            });
        }
        Ok(rung)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Address, Instruction};

    pub fn bit(s: &str, negated: bool) -> BitOperand {
        BitOperand {
            address: s.parse::<Address>().unwrap(),
            negated,
        }
    }

    pub fn net(ops: Vec<Op>) -> Net {
        Net {
            number: 1,
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(i, op)| Instruction {
                    step: i as u32 + 1,
                    offset: 0,
                    op,
                })
                .collect(),
        }
    }

    fn coil(s: &str) -> Coil {
        Coil {
            bit: bit(s, false),
            kind: CoilKind::Write,
        }
    }

    fn c(s: &str) -> Logic {
        Logic::Contact(bit(s, false))
    }

    #[test]
    fn series_with_parallel_branch() {
        // RD.NOT X1.0, AND R6.5, OR R0.0, WRT R0.0  =>  (¬X1.0 · R6.5) ∥ R0.0
        let r = Rung::from_net(&net(vec![
            Op::Load(bit("X1.0", true)),
            Op::And(bit("R6.5", false)),
            Op::Or(bit("R0.0", false)),
            Op::Out(bit("R0.0", false)),
        ]))
        .unwrap();
        assert_eq!(
            r.inputs,
            [Logic::Parallel(vec![
                Logic::Series(vec![Logic::Contact(bit("X1.0", true)), c("R6.5")]),
                c("R0.0"),
            ])]
        );
        assert_eq!(r.coils, [coil("R0.0")]);
    }

    #[test]
    fn block_operations() {
        // (A ∥ B) · (C ∥ D) → WRT E, WRT F
        let r = Rung::from_net(&net(vec![
            Op::Load(bit("R1.0", false)),
            Op::Or(bit("R1.1", false)),
            Op::LoadPush(bit("R1.2", false)),
            Op::Or(bit("R1.3", false)),
            Op::AndBlock,
            Op::Out(bit("R2.0", false)),
            Op::Out(bit("R2.1", false)),
        ]))
        .unwrap();
        assert_eq!(
            r.inputs,
            [Logic::Series(vec![
                Logic::Parallel(vec![c("R1.0"), c("R1.1")]),
                Logic::Parallel(vec![c("R1.2"), c("R1.3")]),
            ])]
        );
        assert_eq!(r.coils.len(), 2);
    }

    #[test]
    fn function_inputs_and_output() {
        let f = FunctionCall {
            number: 36,
            name: "ADDB".into(),
            params: vec![],
            hidden: vec![],
        };
        let r = Rung::from_net(&net(vec![
            Op::Load(bit("R2.7", false)),
            Op::LoadPush(bit("F1.7", false)),
            Op::Function(f.clone()),
            Op::Out(bit("R0.3", false)),
        ]))
        .unwrap();
        assert_eq!(r.inputs, [c("R2.7"), c("F1.7")]);
        assert_eq!(r.function, Some(f.clone()));
        assert_eq!(r.coils, [coil("R0.3")]);

        let alone = Rung::from_net(&net(vec![Op::Function(f)])).unwrap();
        assert!(alone.inputs.is_empty() && alone.coils.is_empty());
    }

    #[test]
    fn set_and_reset_coils() {
        let r = Rung::from_net(&net(vec![
            Op::Load(bit("R1.0", false)),
            Op::Set(bit("R2.0", false)),
            Op::Reset(bit("R2.1", false)),
            Op::Out(bit("R2.2", true)),
        ]))
        .unwrap();
        let kinds: Vec<CoilKind> = r.coils.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [CoilKind::Set, CoilKind::Reset, CoilKind::Write]);
        assert!(r.coils[2].bit.negated);
    }

    #[test]
    fn malformed_nets_are_errors() {
        assert!(Rung::from_net(&net(vec![Op::And(bit("R1.0", false))])).is_err());
        assert!(Rung::from_net(&net(vec![Op::Load(bit("R1.0", false))])).is_err());
        assert!(
            Rung::from_net(&net(vec![
                Op::Load(bit("R1.0", false)),
                Op::Out(bit("R2.0", false)),
                Op::And(bit("R1.1", false)),
            ]))
            .is_err()
        );
    }
}
