//! Cross-reference: every use of every address in a program.

use std::collections::BTreeMap;

use crate::{Address, FunctionCall, Op, Param, Program};

/// What a cross-reference entry is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum XrefKey {
    Address(Address),
    /// A numbered resource of a functional instruction, e.g. timer 3 of
    /// `TMR`. Which functions have one is format knowledge, supplied by
    /// the caller of [`CrossReference::build`].
    Numbered {
        name: String,
        number: u32,
    },
}

/// How an entry is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UseKind {
    Contact {
        negated: bool,
    },
    Coil,
    /// A `SET` coil.
    Set,
    /// A `RST` coil.
    Reset,
    /// Parameter `index` (0-based) of a functional instruction, or the
    /// instruction's own numbered resource.
    Function {
        number: u16,
        name: String,
        index: Option<usize>,
    },
}

impl UseKind {
    /// Whether the use writes the bit: a coil of any kind.
    pub fn writes(&self) -> bool {
        matches!(self, Self::Coil | Self::Set | Self::Reset)
    }
}

/// One use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub net: u32,
    pub step: u32,
    pub kind: UseKind,
}

/// All uses, by key, each list in program order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossReference {
    pub entries: BTreeMap<XrefKey, Vec<Use>>,
}

impl CrossReference {
    /// Index a program. `numbered` names the resource a functional
    /// instruction uses, if any (e.g. `TMR` with timer number 3).
    pub fn build(
        program: &Program,
        numbered: impl Fn(&FunctionCall) -> Option<(String, u32)>,
    ) -> Self {
        let mut entries: BTreeMap<XrefKey, Vec<Use>> = BTreeMap::new();
        for net in &program.nets {
            for ins in &net.instructions {
                let mut add = |key: XrefKey, kind: UseKind| {
                    entries.entry(key).or_default().push(Use {
                        net: net.number,
                        step: ins.step,
                        kind,
                    });
                };
                match &ins.op {
                    Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) => add(
                        XrefKey::Address(b.address),
                        UseKind::Contact { negated: b.negated },
                    ),
                    Op::Out(b) => add(XrefKey::Address(b.address), UseKind::Coil),
                    Op::Set(b) => add(XrefKey::Address(b.address), UseKind::Set),
                    Op::Reset(b) => add(XrefKey::Address(b.address), UseKind::Reset),
                    Op::AndBlock | Op::OrBlock => {}
                    Op::Function(f) => {
                        let kind = |index| UseKind::Function {
                            number: f.number,
                            name: f.name.clone(),
                            index,
                        };
                        if let Some((name, number)) = numbered(f) {
                            add(XrefKey::Numbered { name, number }, kind(None));
                        }
                        for (i, p) in f.params.iter().enumerate() {
                            if let Param::Address(a) = p {
                                add(XrefKey::Address(*a), kind(Some(i)));
                            }
                        }
                    }
                }
            }
        }
        Self { entries }
    }

    /// Uses of one key, in program order.
    pub fn uses(&self, key: &XrefKey) -> &[Use] {
        self.entries.get(key).map_or(&[], Vec::as_slice)
    }

    /// Uses of an address, in program order.
    pub fn uses_of(&self, address: Address) -> &[Use] {
        self.uses(&XrefKey::Address(address))
    }
}

/// Distinct net numbers of the uses that pass `filter`, ascending.
pub fn nets_where(uses: &[Use], filter: impl Fn(&UseKind) -> bool) -> Vec<u32> {
    let mut nets: Vec<u32> = uses
        .iter()
        .filter(|u| filter(&u.kind))
        .map(|u| u.net)
        .collect();
    nets.dedup();
    nets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rung::tests::{bit, net};
    use crate::{Net, Op};

    fn program() -> Program {
        let timer = FunctionCall {
            number: 3,
            name: "TMR".into(),
            params: vec![Param::Number(8)],
            hidden: vec![],
        };
        let add = FunctionCall {
            number: 36,
            name: "ADDB".into(),
            params: vec![
                Param::Hex(1),
                Param::Address("D100".parse().unwrap()),
                Param::Constant(1),
                Param::Address("D100".parse().unwrap()),
            ],
            hidden: vec![],
        };
        let mut n1 = net(vec![
            Op::Load(bit("R1.0", false)),
            Op::Or(bit("R2.0", false)),
            Op::Out(bit("R2.0", false)),
        ]);
        n1.number = 1;
        let mut n2: Net = net(vec![
            Op::Load(bit("R2.0", true)),
            Op::Function(timer),
            Op::Out(bit("R3.0", false)),
        ]);
        n2.number = 2;
        let mut n3 = net(vec![Op::Load(bit("R3.0", false)), Op::Function(add)]);
        n3.number = 3;
        Program {
            nets: vec![n1, n2, n3],
            ..Program::default()
        }
    }

    fn numbered(f: &FunctionCall) -> Option<(String, u32)> {
        match (f.name.as_str(), f.params.first()) {
            ("TMR", Some(Param::Number(n))) => Some(("TMR".into(), *n)),
            _ => None,
        }
    }

    #[test]
    fn contacts_coils_and_parameters() {
        let x = CrossReference::build(&program(), numbered);
        let r2 = x.uses_of("R2.0".parse().unwrap());
        assert_eq!(r2.len(), 3);
        assert_eq!(
            nets_where(r2, |k| matches!(k, UseKind::Contact { .. })),
            [1, 2]
        );
        assert_eq!(nets_where(r2, |k| *k == UseKind::Coil), [1]);

        let d100 = x.uses_of("D100".parse().unwrap());
        assert_eq!(d100.len(), 2, "both parameters listed");
        assert_eq!(nets_where(d100, |_| true), [3], "net listed once");
    }

    #[test]
    fn numbered_resources() {
        let x = CrossReference::build(&program(), numbered);
        let t = x.uses(&XrefKey::Numbered {
            name: "TMR".into(),
            number: 8,
        });
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].net, 2);
        assert!(
            x.uses(&XrefKey::Numbered {
                name: "TMR".into(),
                number: 9
            })
            .is_empty()
        );
    }
}
