//! Consistency checks over a program and its cross-reference: things worth
//! a second look, not necessarily errors.

use crate::{Address, CrossReference, Program, Symbol, UseKind, XrefKey};

/// Bit addresses written by more than one `WRT` coil, with the nets of the
/// coils. `SET`/`RST` pairs write a bit in several places by design.
pub fn multiple_coils(xref: &CrossReference) -> Vec<(Address, Vec<u32>)> {
    xref.entries
        .iter()
        .filter_map(|(key, uses)| {
            let XrefKey::Address(a) = key else {
                return None;
            };
            let nets: Vec<u32> = uses
                .iter()
                .filter(|u| u.kind == UseKind::Coil)
                .map(|u| u.net)
                .collect();
            (nets.len() > 1).then_some((*a, nets))
        })
        .collect()
}

/// Bits read by contacts that no coil writes, leaving out areas that
/// `set_outside` says are written from outside the ladder (inputs,
/// parameters). Returned with the nets that read them.
pub fn read_never_written(
    xref: &CrossReference,
    set_outside: impl Fn(Address) -> bool,
) -> Vec<(Address, Vec<u32>)> {
    xref.entries
        .iter()
        .filter_map(|(key, uses)| {
            let XrefKey::Address(a) = key else {
                return None;
            };
            if a.bit.is_none() || set_outside(*a) {
                return None;
            }
            if uses.iter().any(|u| u.kind.writes()) {
                return None;
            }
            let mut nets: Vec<u32> = uses
                .iter()
                .filter(|u| matches!(u.kind, UseKind::Contact { .. }))
                .map(|u| u.net)
                .collect();
            nets.dedup();
            (!nets.is_empty()).then_some((*a, nets))
        })
        .collect()
}

/// Symbols whose address the ladder never uses.
pub fn unused_symbols<'a>(program: &'a Program, xref: &CrossReference) -> Vec<&'a Symbol> {
    program
        .symbols
        .iter()
        .filter(|s| xref.uses_of(s.address).is_empty())
        .collect()
}

/// Addresses the ladder uses that have no symbol, with their nets.
pub fn without_symbol(program: &Program, xref: &CrossReference) -> Vec<(Address, Vec<u32>)> {
    let named = program.symbol_index();
    xref.entries
        .iter()
        .filter_map(|(key, uses)| {
            let XrefKey::Address(a) = key else {
                return None;
            };
            if named.contains_key(a) {
                return None;
            }
            let mut nets: Vec<u32> = uses.iter().map(|u| u.net).collect();
            nets.dedup();
            Some((*a, nets))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Op;
    use crate::program::{Instruction, Net};
    use crate::rung::tests::bit;

    /// Net 1: X1.0 → R0.0; net 2: ¬R5.1 → R0.0 again. R7.7 is named but unused.
    fn program() -> Program {
        let ins = |step, op| Instruction {
            offset: 0,
            step,
            op,
        };
        let net = |number, ops: Vec<Op>| Net {
            number,
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(i, op)| ins(i as u32 + 1, op))
                .collect(),
        };
        Program {
            info: vec![],
            symbols: vec![
                Symbol {
                    address: "R0.0".parse().unwrap(),
                    name: "RUN".into(),
                    comment: String::new(),
                },
                Symbol {
                    address: "R7.7".parse().unwrap(),
                    name: "SPARE".into(),
                    comment: String::new(),
                },
            ],
            messages: vec![],
            nets: vec![
                net(
                    1,
                    vec![Op::Load(bit("X1.0", false)), Op::Out(bit("R0.0", false))],
                ),
                net(
                    2,
                    vec![Op::Load(bit("R5.1", true)), Op::Out(bit("R0.0", false))],
                ),
            ],
        }
    }

    #[test]
    fn finds_each_kind_of_finding() {
        let p = program();
        let xref = CrossReference::build(&p, |_| None);
        let r00: Address = "R0.0".parse().unwrap();
        assert_eq!(multiple_coils(&xref), [(r00, vec![1, 2])]);
        // X is set outside the ladder; R5.1 is read but never written.
        let outside = |a: Address| a.area.letter() == 'X';
        assert_eq!(
            read_never_written(&xref, outside),
            [("R5.1".parse().unwrap(), vec![2])]
        );
        let unused: Vec<&str> = unused_symbols(&p, &xref)
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(unused, ["SPARE"]);
        let unnamed: Vec<String> = without_symbol(&p, &xref)
            .iter()
            .map(|(a, _)| a.to_string())
            .collect();
        assert_eq!(unnamed, ["R5.1", "X1.0"]);
    }
}
