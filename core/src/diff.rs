//! Comparing two programs: which nets changed, were added or removed, and
//! which symbols and title fields differ.
//!
//! Nets are matched in order by content (their instructions, ignoring step
//! numbers), so a net inserted or removed early in the program does not
//! make every later net look changed.

use std::collections::BTreeMap;

use crate::{Address, Net, Op, Program, Symbol};

/// One step of an alignment of two sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// `a[i]` and `b[j]` are equal.
    Keep(usize, usize),
    /// `a[i]` is not in `b`.
    Delete(usize),
    /// `b[j]` is not in `a`.
    Insert(usize),
}

/// Align `a` and `b` along their longest common subsequence.
pub fn align<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> Vec<Edit> {
    let (n, m) = (a.len(), b.len());
    // lcs[i][j] = length of the LCS of a[i..] and b[j..].
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if eq(&a[i], &b[j]) {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut edits = Vec::with_capacity(n.max(m));
    while i < n || j < m {
        if i < n && j < m && eq(&a[i], &b[j]) {
            edits.push(Edit::Keep(i, j));
            i += 1;
            j += 1;
        } else if j == m || (i < n && lcs[i + 1][j] >= lcs[i][j + 1]) {
            edits.push(Edit::Delete(i));
            i += 1;
        } else {
            edits.push(Edit::Insert(j));
            j += 1;
        }
    }
    edits
}

/// How a net differs between program A and program B (net numbers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetChange {
    Same { a: u32, b: u32 },
    Changed { a: u32, b: u32 },
    Removed { a: u32 },
    Added { b: u32 },
}

fn ops(net: &Net) -> Vec<&Op> {
    net.instructions.iter().map(|i| &i.op).collect()
}

/// Compare the nets of `a` and `b`. Between two matching nets, removed and
/// added nets are paired up in order as changed nets; the rest stay
/// removed or added.
pub fn diff_nets(a: &Program, b: &Program) -> Vec<NetChange> {
    let edits = align(&a.nets, &b.nets, |x, y| ops(x) == ops(y));
    let mut out = Vec::new();
    let mut removed: Vec<u32> = Vec::new();
    let mut added: Vec<u32> = Vec::new();
    let flush = |out: &mut Vec<NetChange>, removed: &mut Vec<u32>, added: &mut Vec<u32>| {
        let paired = removed.len().min(added.len());
        for k in 0..paired {
            out.push(NetChange::Changed {
                a: removed[k],
                b: added[k],
            });
        }
        out.extend(removed[paired..].iter().map(|&a| NetChange::Removed { a }));
        out.extend(added[paired..].iter().map(|&b| NetChange::Added { b }));
        removed.clear();
        added.clear();
    };
    for e in edits {
        match e {
            Edit::Keep(i, j) => {
                flush(&mut out, &mut removed, &mut added);
                out.push(NetChange::Same {
                    a: a.nets[i].number,
                    b: b.nets[j].number,
                });
            }
            Edit::Delete(i) => removed.push(a.nets[i].number),
            Edit::Insert(j) => added.push(b.nets[j].number),
        }
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

/// A symbol that differs: added (`before` is `None`), removed (`after` is
/// `None`), or with a different name or comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolChange {
    pub address: Address,
    pub before: Option<Symbol>,
    pub after: Option<Symbol>,
}

/// Symbols of `a` and `b` that differ, by address.
pub fn diff_symbols(a: &Program, b: &Program) -> Vec<SymbolChange> {
    let mut both: BTreeMap<Address, (Option<&Symbol>, Option<&Symbol>)> = BTreeMap::new();
    for s in &a.symbols {
        both.entry(s.address).or_default().0 = Some(s);
    }
    for s in &b.symbols {
        both.entry(s.address).or_default().1 = Some(s);
    }
    both.into_iter()
        .filter(|(_, (x, y))| x != y)
        .map(|(address, (x, y))| SymbolChange {
            address,
            before: x.cloned(),
            after: y.cloned(),
        })
        .collect()
}

/// Title fields (label, value in A, value in B) whose values differ.
pub fn diff_info(a: &Program, b: &Program) -> Vec<(String, Option<String>, Option<String>)> {
    let mut labels: Vec<&str> = a.info.iter().map(|f| f.label.as_str()).collect();
    for f in &b.info {
        if !labels.contains(&f.label.as_str()) {
            labels.push(&f.label);
        }
    }
    let value = |p: &Program, label: &str| {
        p.info
            .iter()
            .find(|f| f.label == label)
            .map(|f| f.value.clone())
    };
    labels
        .into_iter()
        .map(|l| (l.to_string(), value(a, l), value(b, l)))
        .filter(|(_, x, y)| x != y)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{InfoField, Instruction};
    use crate::rung::tests::bit;

    fn net(number: u32, ops: Vec<Op>) -> Net {
        Net {
            number,
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(i, op)| Instruction {
                    step: 100 * number + i as u32,
                    offset: 0,
                    op,
                })
                .collect(),
        }
    }

    /// Net `n` reads X(n).0 into R(n).0, so every net is different.
    fn simple(n: u32) -> Net {
        net(
            n,
            vec![
                Op::Load(bit(&format!("X{n}.0"), false)),
                Op::Out(bit(&format!("R{n}.0"), false)),
            ],
        )
    }

    fn program(nets: Vec<Net>) -> Program {
        Program {
            nets,
            ..Program::default()
        }
    }

    #[test]
    fn aligns_sequences() {
        let a = [1, 2, 3, 4];
        let b = [1, 3, 4, 5];
        let e = align(&a, &b, |x, y| x == y);
        use Edit::*;
        assert_eq!(
            e,
            [Keep(0, 0), Delete(1), Keep(2, 1), Keep(3, 2), Insert(3)]
        );
        assert!(align::<u8>(&[], &[], |x, y| x == y).is_empty());
    }

    #[test]
    fn finds_changed_removed_and_added_nets() {
        // A: 1 2 3 4 5. B: net 2 removed, net 4 edited, a new net at the
        // end; B's nets are renumbered.
        let a = program((1..=5).map(simple).collect());
        let mut b_nets = vec![simple(1), simple(3), simple(4), simple(5), simple(9)];
        b_nets[2] = net(
            4,
            vec![Op::Load(bit("X4.0", true)), Op::Out(bit("R4.0", false))],
        );
        for (i, n) in b_nets.iter_mut().enumerate() {
            n.number = i as u32 + 1;
        }
        let b = program(b_nets);
        use NetChange::*;
        assert_eq!(
            diff_nets(&a, &b),
            [
                Same { a: 1, b: 1 },
                Removed { a: 2 },
                Same { a: 3, b: 2 },
                Changed { a: 4, b: 3 },
                Same { a: 5, b: 4 },
                Added { b: 5 },
            ]
        );
        // Step numbers alone do not make a net different.
        let mut c = a.clone();
        c.nets[0].instructions[0].step = 999;
        assert!(diff_nets(&a, &c).iter().all(|d| matches!(d, Same { .. })));
    }

    #[test]
    fn finds_symbol_and_title_changes() {
        let sym = |a: &str, name: &str| Symbol {
            address: a.parse().unwrap(),
            name: name.into(),
            comment: String::new(),
        };
        let field = |l: &str, v: &str| InfoField {
            label: l.into(),
            value: v.into(),
        };
        let a = Program {
            info: vec![field("Edition", "C"), field("Name", "X")],
            symbols: vec![sym("R0.0", "RUN"), sym("R0.1", "OLD")],
            ..Program::default()
        };
        let b = Program {
            info: vec![field("Edition", "D"), field("Name", "X")],
            symbols: vec![sym("R0.0", "RUN2"), sym("R0.2", "NEW")],
            ..Program::default()
        };
        let changes: Vec<(String, Option<String>, Option<String>)> = diff_symbols(&a, &b)
            .into_iter()
            .map(|c| {
                (
                    c.address.to_string(),
                    c.before.map(|s| s.name),
                    c.after.map(|s| s.name),
                )
            })
            .collect();
        assert_eq!(
            changes,
            [
                ("R0.0".into(), Some("RUN".into()), Some("RUN2".into())),
                ("R0.1".into(), Some("OLD".into()), None),
                ("R0.2".into(), None, Some("NEW".into())),
            ]
        );
        assert_eq!(
            diff_info(&a, &b),
            [("Edition".into(), Some("C".into()), Some("D".into()))]
        );
    }
}
