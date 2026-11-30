//! The decoded ladder compared net by net with the printout.
//! Skipped when the private files are absent (public CI).

use fanuc_pmc::container;
use fanuc_pmc::header::Header;
use fanuc_pmc::ladder::{self, RB2_TABLES};
use fanuc_printout::Printout;
use fanuc_printout::ladder::{CellKind, LadderNet};
use redel_core::{Net, Op, Program};
use test_support::require_private;

fn load() -> Option<(Program, Vec<LadderNet>)> {
    let rom = test_support::read_private("STAR.ROM")?;
    let prt = test_support::read_private("PRTDAT.DMP")?;
    let image = container::load(&rom).unwrap();
    let header = Header::parse(&image.data).unwrap();
    let program = ladder::decode(&image.data, &header).unwrap();
    let printed = fanuc_printout::ladder::parse(&Printout::from_bytes(&prt)).unwrap();
    Some((program, printed))
}

/// Contacts and coils of a decoded net, sorted, in printout terms.
fn rom_cells(net: &Net) -> Vec<String> {
    let mut v: Vec<String> = net
        .instructions
        .iter()
        .filter_map(|i| match &i.op {
            Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) => {
                let kind = if b.negated {
                    CellKind::NegatedContact
                } else {
                    CellKind::Contact
                };
                Some(format!("{kind:?} {}", b.address))
            }
            Op::Out(b) => {
                assert!(!b.negated);
                Some(format!("{:?} {}", CellKind::Coil, b.address))
            }
            _ => None,
        })
        .collect();
    v.sort();
    v
}

/// The bit operand of a contact instruction, ignoring load/series/parallel.
fn operand(op: &Op) -> Option<redel_core::BitOperand> {
    match op {
        Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) => Some(*b),
        _ => None,
    }
}

fn printed_cells(net: &LadderNet) -> Vec<String> {
    let mut v: Vec<String> = net
        .cells
        .iter()
        .map(|c| format!("{:?} {}", c.kind, c.address))
        .collect();
    v.sort();
    v
}

fn rom_functions(net: &Net) -> Vec<String> {
    net.instructions
        .iter()
        .filter(|i| matches!(i.op, Op::Function(_)))
        .map(|i| ladder::mnemonic(&i.op, &RB2_TABLES))
        .collect()
}

fn printed_functions(net: &LadderNet) -> Vec<String> {
    net.functions
        .iter()
        .map(|b| {
            let mut s = format!("SUB{} {}", b.number, b.name);
            for p in &b.params {
                s.push(' ');
                s.push_str(p);
            }
            s
        })
        .collect()
}

#[test]
fn every_net_matches_the_printout() {
    let Some((program, printed)) = load() else {
        eprintln!("skipped: private test files not present");
        return;
    };
    assert_eq!(program.nets.len(), 564);
    assert_eq!(printed.len(), 564);

    let mut diffs = Vec::new();
    let mut misprinted_steps = Vec::new();
    for (i, (rom, prt)) in program.nets.iter().zip(&printed).enumerate() {
        let n = prt.number;
        if rom.number != n {
            diffs.push(format!("net {n}: ROM net number {}", rom.number));
        }
        let mut step_ok = rom.first_step() == Some(prt.first_step);
        if !step_ok && i > 0 {
            // Known printout quirk: the printed first step is that of an
            // earlier instruction in the previous net reading the same
            // operand with the same polarity. Accept exactly that case.
            let first = operand(&rom.instructions[0].op);
            let earlier = program.nets[i - 1]
                .instructions
                .iter()
                .find(|ins| ins.step == prt.first_step);
            if first.is_some() && earlier.is_some_and(|e| operand(&e.op) == first) {
                misprinted_steps.push(n);
                step_ok = true;
            }
        }
        if !step_ok {
            diffs.push(format!(
                "net {n}: first step ROM {:?}, printout {}",
                rom.first_step(),
                prt.first_step
            ));
        }
        let (rc, pc) = (rom_cells(rom), printed_cells(prt));
        if rc != pc {
            diffs.push(format!(
                "net {n}: cells\n  ROM      {rc:?}\n  printout {pc:?}"
            ));
        }
        let (rf, pf) = (rom_functions(rom), printed_functions(prt));
        if rf != pf {
            diffs.push(format!(
                "net {n}: functions\n  ROM      {rf:?}\n  printout {pf:?}"
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "{} differences:\n{}",
        diffs.len(),
        diffs
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(misprinted_steps, [121, 149, 153, 157]);

    // END2 closes the program on step 3654.
    let last = program.nets.last().unwrap();
    assert_eq!(last.first_step(), Some(3654));
    assert_eq!(rom_functions(last), ["SUB2 END2"]);
}

#[test]
fn decoder_consumes_the_whole_ladder() {
    let image = container::load(&require_private!("STAR.ROM")).unwrap();
    let header = Header::parse(&image.data).unwrap();
    let program = ladder::decode(&image.data, &header).unwrap();
    let steps: u32 = program.nets.iter().map(Net::steps).sum();
    assert_eq!(steps, 3654);
    let last = program.nets.last().unwrap().instructions.last().unwrap();
    assert_eq!(last.offset, 0xC708, "END2 is the last instruction");
}

#[test]
fn every_net_lays_out_as_a_diagram() {
    use redel_core::layout::CellKind as Grid;
    use redel_core::{Diagram, Rung};

    let Some((program, printed)) = load() else {
        eprintln!("skipped: private test files not present");
        return;
    };
    let mut same_height = 0;
    let mut taller = Vec::new();
    for (net, prt) in program.nets.iter().zip(&printed) {
        let rung = Rung::from_net(net).unwrap_or_else(|e| panic!("net {}: {e}", net.number));
        let d = Diagram::new(&rung);

        // The diagram holds exactly the net's contacts and coils.
        let mut drawn: Vec<String> = d
            .cells
            .iter()
            .filter_map(|c| match c.kind {
                Grid::Contact(b) => {
                    let kind = if b.negated {
                        CellKind::NegatedContact
                    } else {
                        CellKind::Contact
                    };
                    Some(format!("{kind:?} {}", b.address))
                }
                Grid::Coil(b, _) => Some(format!("{:?} {}", CellKind::Coil, b.address)),
                Grid::Wire => None,
            })
            .collect();
        drawn.sort();
        assert_eq!(drawn, rom_cells(net), "net {}", net.number);
        assert_eq!(
            d.function.is_some(),
            rung.function.is_some(),
            "net {}",
            net.number
        );

        // Height compared with the printout (information only: the printout
        // gives function boxes one row per parameter).
        if u32::from(d.rows) == prt.rows {
            same_height += 1;
        } else if u32::from(d.rows) > prt.rows {
            taller.push(net.number);
        }
    }
    eprintln!(
        "diagram height equals printout rows in {same_height} of {} nets; taller in {:?}",
        program.nets.len(),
        taller
    );
    assert!(
        taller.is_empty(),
        "diagrams taller than the printout: {taller:?}"
    );
}
