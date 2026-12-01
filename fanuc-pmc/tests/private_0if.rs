//! 30i-series memory-card save from a 0i-TF (private files in
//! `victor-0i-f/`). Only standard FANUC signals, counts and structure are
//! checked here; no builder symbol names or texts.

use fanuc_pmc::container::ContainerKind;
use fanuc_pmc::rom::{self, PmcKind};
use redel_core::{Op, Param, Rung};
use test_support::require_private;

fn functions(rom: &rom::Rom, name: &str) -> usize {
    rom.program
        .nets
        .iter()
        .flat_map(|n| &n.instructions)
        .filter(|i| matches!(&i.op, Op::Function(f) if f.name == name))
        .count()
}

#[test]
fn symbols_and_messages() {
    let rom = rom::load(&require_private!("victor-0i-f/PMC1.001")).unwrap();
    assert_eq!(rom.container, ContainerKind::MemoryCard);
    assert_eq!(rom.kind, PmcKind::Series30i);
    let p = &rom.program;

    let find = |name: &str| {
        p.symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol {name}"))
            .address
            .to_string()
    };
    for (name, address) in [
        ("ST", "G7.2"),
        ("*SP", "G8.5"),
        ("ERS", "G8.7"),
        ("FIN", "G4.3"),
        ("OP", "F0.7"),
        ("SPL", "F0.4"),
        ("MF", "F7.0"),
        ("AL", "F1.0"),
        ("RST", "F1.1"),
        // System relays: zero flag and the 1 s clock.
        ("ZERO", "R9000.0"),
        ("1S", "R9091.6"),
    ] {
        assert_eq!(find(name), address, "{name}");
    }

    // Fixed table: 2220 bit and 270 byte entries, 31 of them blank.
    assert_eq!(p.symbols.len(), 2459);
    assert_eq!(rom.undecoded_symbols, 0);
    assert_eq!(p.messages.len(), 508);

    // Timer symbols name every second T byte, counter symbols every fourth
    // C byte (preset and current value).
    let on_grid = |area: char, step: u32| {
        let s: Vec<_> = p
            .symbols
            .iter()
            .filter(|s| s.address.area.letter() == area)
            .collect();
        !s.is_empty()
            && s.iter()
                .all(|s| s.address.bit.is_none() && s.address.byte % step == 0)
    };
    assert!(on_grid('T', 2) && on_grid('C', 4));

    // The 0i-F leaves the PMC software field blank.
    assert!(p.info.iter().all(|f| f.label != "PMC control software"));
}

#[test]
fn ladder_replays_into_rungs() {
    let rom = rom::load(&require_private!("victor-0i-f/PMC1.001")).unwrap();
    let nets = &rom.program.nets;
    assert_eq!(nets.len(), 1955);
    let failures = nets.iter().filter(|n| Rung::from_net(n).is_err()).count();
    assert_eq!(failures, 0);

    assert_eq!(
        (
            functions(&rom, "END1"),
            functions(&rom, "END2"),
            functions(&rom, "END")
        ),
        (1, 1, 1)
    );
    assert_eq!(functions(&rom, "SP"), 55);
    assert_eq!(functions(&rom, "SPE"), 55);
    assert_eq!(functions(&rom, "CODB"), 10);
    assert_eq!(functions(&rom, "CALLU"), 32);

    // Net 1 reads the emergency-stop input.
    let first = &nets[0].instructions[0].op;
    assert!(matches!(first, Op::Load(b) if b.negated && b.address.to_string() == "X8.4"));
}

#[test]
fn parameter_backup_matches_the_ladder() {
    use fanuc_pmc::params::{Numbering, PmcParams};
    let params = PmcParams::parse(&require_private!("victor-0i-f/PMC1_PRM.001")).unwrap();
    assert_eq!(params.numbering, Numbering::Series30i);
    assert_eq!(params.count('T'), 250);
    assert_eq!(params.count('C'), 200);
    assert_eq!(params.count('K'), 200);
    assert_eq!(params.count('D'), 140);
    assert_eq!(params.data_groups.len(), 6);

    // Every CTR counter has a preset.
    let rom = rom::load(&require_private!("victor-0i-f/PMC1.001")).unwrap();
    for n in rom.program.nets.iter().flat_map(|n| &n.instructions) {
        if let Op::Function(f) = &n.op {
            if f.name == "CTR" {
                let Some(Param::Number(c)) = f.params.first() else {
                    panic!("CTR without a number")
                };
                assert!(params.counter(*c).is_some(), "CTR {c}");
            }
        }
    }
}
