//! 30i-series memory-card saves (private files from a 31i-A).
//!
//! Machine-specific expectations (symbol names, comments, message texts,
//! title data) live next to the files in the git-ignored
//! `robodrill-31i/expected.txt`, one `kind<TAB>key<TAB>value` per line;
//! the addresses in it were read off the CNC's PMC signal-status screen.
//! Only standard FANUC signals, counts and structure are checked here.

use fanuc_pmc::container::ContainerKind;
use fanuc_pmc::rom::{self, PmcKind};
use redel_core::{Op, Rung};
use test_support::require_private;

/// The expectation lines, split on tabs.
fn expected() -> Option<Vec<Vec<String>>> {
    let text = String::from_utf8(test_support::read_private("robodrill-31i/expected.txt")?).ok()?;
    Some(
        text.lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.split('\t').map(str::to_string).collect())
            .collect(),
    )
}

fn find<'a>(rom: &'a rom::Rom, name: &str) -> &'a redel_core::Symbol {
    rom.program
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no symbol {name}"))
}

#[test]
fn main_pmc_symbols_and_messages() {
    let rom = rom::load(&require_private!("robodrill-31i/PMC1_LAD.000")).unwrap();
    assert_eq!(rom.container, ContainerKind::MemoryCard);
    assert_eq!(rom.kind, PmcKind::Series30i);
    assert!(!rom.program.nets.is_empty());

    // Standard FANUC interface signals and byte signals.
    for (name, address) in [
        ("*ESP", "G8.4"),
        ("ST", "G7.2"),
        ("OP", "F0.7"),
        ("MF", "F7.0"),
        ("*FV", "G12"),
        ("JOV", "G10"),
    ] {
        assert_eq!(find(&rom, name).address.to_string(), address, "{name}");
    }

    let p = &rom.program;
    assert_eq!(p.symbols.len() + rom.undecoded_symbols, 4798 - 648);
    assert_eq!(p.messages.len(), 121);

    let Some(expected) = expected() else {
        eprintln!("skipped machine-specific checks: expected.txt not present");
        return;
    };
    for line in expected {
        let field = |i: usize| line.get(i).map_or("", String::as_str);
        match field(0) {
            "symbol" => assert_eq!(find(&rom, field(1)).address.to_string(), field(2)),
            "comment" => assert_eq!(find(&rom, field(1)).comment, field(2)),
            "message" => {
                let m = p
                    .messages
                    .iter()
                    .find(|m| m.address.to_string() == field(1));
                assert_eq!(m.map(|m| m.text.as_str()), Some(field(2)), "{}", field(1));
            }
            "info" => {
                let f = p.info.iter().find(|f| f.label == field(1));
                assert_eq!(f.map(|f| f.value.as_str()), Some(field(2)), "{}", field(1));
            }
            _ => {}
        }
    }
}

#[test]
fn main_pmc_ladder_replays_into_rungs() {
    let rom = rom::load(&require_private!("robodrill-31i/PMC1_LAD.000")).unwrap();
    let nets = &rom.program.nets;
    let failures: Vec<String> = nets
        .iter()
        .filter_map(|n| {
            Rung::from_net(n)
                .err()
                .map(|e| format!("net {}: {e}", n.number))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} nets fail: {:?}",
        failures.len(),
        &failures[..failures.len().min(10)]
    );
    assert_eq!(nets.len(), 3633);

    // Net 1 is the always-on bit: RD b, OR.NOT b, WRT b on one bit.
    let ops = &nets[0].instructions;
    let b = match &ops[0].op {
        Op::Load(b) if !b.negated => b.address,
        other => panic!("net 1 starts with {other:?}"),
    };
    assert!(matches!(&ops[1].op, Op::Or(o) if o.negated && o.address == b));
    assert!(matches!(&ops[2].op, Op::Out(o) if !o.negated && o.address == b));

    let functions = |name: &str| {
        nets.iter()
            .flat_map(|n| &n.instructions)
            .filter(|i| matches!(&i.op, Op::Function(f) if f.name == name))
            .count()
    };
    assert_eq!(
        (functions("END1"), functions("END2"), functions("END")),
        (1, 1, 1)
    );
    assert_eq!(functions("SP"), functions("SPE"));
}

#[test]
fn safety_pmc_has_a_fixed_symbol_table() {
    let rom = rom::load(&require_private!("robodrill-31i/PMCS.000")).unwrap();
    assert_eq!(rom.kind, PmcKind::Series30i);
    // 110 entries, 7 of them blank.
    assert_eq!(rom.program.symbols.len() + rom.undecoded_symbols, 103);

    for line in expected().unwrap_or_default() {
        if let [kind, name, address, comment] = line.as_slice() {
            if kind == "safety" {
                let s = find(&rom, name);
                assert_eq!(
                    (s.address.to_string(), s.comment.as_str()),
                    (address.clone(), comment.as_str())
                );
            }
        }
    }
}

#[test]
fn second_pmc_loads_empty() {
    let rom = rom::load(&require_private!("robodrill-31i/PMC2.000")).unwrap();
    assert_eq!(rom.kind, PmcKind::Series30i);
    assert!(rom.program.messages.is_empty());
}

#[test]
fn parameter_backup_matches_the_ladder() {
    use fanuc_pmc::params::{Numbering, PmcParams};
    let params = PmcParams::parse(&require_private!("robodrill-31i/PMC1_PRM.000")).unwrap();
    assert_eq!(params.numbering, Numbering::Series30i);
    // T0-T498, C0-C398, K0-K99 and K900-K999, one data-table group over
    // D0-D9999.
    assert_eq!(params.count('T'), 250);
    assert_eq!(params.count('C'), 200);
    assert_eq!(params.count('K'), 200);
    assert_eq!(params.count('D'), 10_000);
    assert_eq!(params.data_groups.len(), 1);
    assert_eq!(params.data_groups[0].length, 10_000);

    // Nearly every timer with a preset is used by a TMR in the ladder.
    let rom = rom::load(&require_private!("robodrill-31i/PMC1_LAD.000")).unwrap();
    let used: std::collections::BTreeSet<u32> = rom
        .program
        .nets
        .iter()
        .flat_map(|n| &n.instructions)
        .filter_map(|i| match &i.op {
            Op::Function(f) if f.number == 3 => match f.params.first() {
                Some(redel_core::Param::Number(n)) => Some(*n),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let preset: Vec<u32> = (1..=250)
        .filter(|&n| params.timer(n).is_some_and(|t| t.raw != 0))
        .collect();
    let unused = preset.iter().filter(|n| !used.contains(n)).count();
    assert!(
        preset.len() > 50 && unused <= 1,
        "{unused} of {} presets unused",
        preset.len()
    );

    // Presets as the control's timer screen shows them.
    for line in expected().unwrap_or_default() {
        if let [kind, n, shown] = line.as_slice() {
            if kind == "timer" {
                let t = params.timer(n.parse().unwrap()).unwrap();
                assert_eq!(&t.describe(), shown, "TMR {n}");
            }
        }
    }
}
