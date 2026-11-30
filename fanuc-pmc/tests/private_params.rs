//! The Star PMC parameter backup (`ParamPMC`), read and checked against
//! the decoded ladder. Skipped when the private files are absent.

use std::collections::BTreeSet;

use fanuc_pmc::ladder::numbered_resource;
use fanuc_pmc::params::{DataType, PmcParams};
use redel_core::{Address, Op};
use test_support::require_private;

#[test]
fn timer_presets_belong_to_the_ladders_timers() {
    let params = PmcParams::parse(&require_private!("ParamPMC")).unwrap();
    let rom = fanuc_pmc::rom::load(&require_private!("STAR.ROM")).unwrap();

    // Timers the ladder uses (TMR, SUB 3).
    let used: BTreeSet<u32> = rom
        .program
        .nets
        .iter()
        .flat_map(|n| &n.instructions)
        .filter_map(|i| match &i.op {
            Op::Function(f) if f.number == 3 => numbered_resource(f).map(|(_, n)| n),
            _ => None,
        })
        .collect();
    assert_eq!(used.len(), 23);

    // 40 timers in the file; every non-zero preset is a timer the ladder
    // uses (two used timers, 10 and 19, are set to 0).
    assert_eq!(params.count('T'), 40);
    let set: BTreeSet<u32> = (1..=40)
        .filter(|&n| params.timer(n).is_some_and(|t| t.raw != 0))
        .collect();
    assert!(set.is_subset(&used), "unused timers with a preset: {set:?}");
    let zero: Vec<u32> = used.difference(&set).copied().collect();
    assert_eq!(zero, [10, 19]);

    // Units: 48 ms steps for timers 1-8, 8 ms for the others, as on the
    // 31i-A timer screen; e.g. timer 9 = 1250 x 8 ms = 10 s.
    assert_eq!(params.timer(9).unwrap().millis(), Some(10_000));
    assert_eq!(params.timer(6).unwrap().millis(), Some(18_000));
}

#[test]
fn keep_relays_and_data_table() {
    let params = PmcParams::parse(&require_private!("ParamPMC")).unwrap();
    let rom = fanuc_pmc::rom::load(&require_private!("STAR.ROM")).unwrap();
    let symbol = |a: &str| {
        let a: Address = a.parse().unwrap();
        rom.program.symbols.iter().any(|s| s.address == a)
    };

    // K5 = 00001000: bit 7 is written first, so K5.3 is set, and K5.3 is
    // a defined keep relay (WKEJ.P) while K5.4 is not.
    assert_eq!(params.count('K'), 20);
    assert_eq!(params.bit('K', 5, 3), Some(true));
    assert!(symbol("K5.3") && !symbol("K5.4"));

    // Ten data-table groups, back to back from D0.
    let groups = &params.data_groups;
    assert_eq!(groups.len(), 10);
    assert_eq!(groups[0].start, 0);
    for pair in groups.windows(2) {
        assert_eq!(pair[1].start, pair[0].start + pair[0].length);
    }
    // Each value sits at the start of its group or right after the one
    // before, one data width apart.
    let entries: Vec<(u32, u32)> = params.entries('D').map(|(b, v)| (b, v.bytes)).collect();
    for pair in entries.windows(2) {
        let ((a, width), (b, _)) = (pair[0], pair[1]);
        let starts_group = groups.iter().any(|g| g.start == b);
        assert!(b == a + width || starts_group, "D{a} then D{b}");
    }
    assert_eq!(groups[1].data_type, DataType::DoubleWord);
    assert_eq!(params.value('D', 14).map(|v| v.value), Some(100));
}
