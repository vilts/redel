//! Ladder operand encoding checked against the printout's cross reference.
//! Skipped when the private files are absent (public CI).

use std::collections::BTreeSet;

use fanuc_pmc::address_map::{Block, RB2};
use fanuc_pmc::container;
use fanuc_pmc::header::Header;
use fanuc_pmc::ladder;
use fanuc_printout::Printout;
use fanuc_printout::xref::{self, XrefKey};
use redel_core::{Address, Op};
use test_support::require_private;

#[test]
fn ladder_operands_match_cross_reference() {
    let image = container::load(&require_private!("STAR.ROM")).unwrap();
    let header = Header::parse(&image.data).unwrap();
    let program = ladder::decode(&image.data, &header).unwrap();
    let printout = Printout::from_bytes(&require_private!("PRTDAT.DMP"));
    let entries = xref::parse(&printout).unwrap();

    let bit_addr = |k: &XrefKey| match k {
        XrefKey::Address(a) if a.bit.is_some() => Some(*a),
        _ => None,
    };
    let contacts: BTreeSet<Address> = entries
        .iter()
        .filter(|e| !e.contacts.is_empty())
        .filter_map(|e| bit_addr(&e.key))
        .collect();
    let coils: BTreeSet<Address> = entries
        .iter()
        .filter(|e| !e.coils.is_empty())
        .filter_map(|e| bit_addr(&e.key))
        .collect();

    let end1 = program
        .nets
        .iter()
        .flat_map(|n| &n.instructions)
        .find(|i| matches!(&i.op, Op::Function(f) if f.number == 1))
        .expect("END1")
        .offset;
    assert_eq!(end1, 0x9106);

    let mut seen_contacts = BTreeSet::new();
    let mut seen_coils = BTreeSet::new();
    let mut problems = Vec::new();
    for net in &program.nets {
        for ins in &net.instructions {
            let (b, is_coil) = match &ins.op {
                Op::Load(b) | Op::LoadPush(b) | Op::And(b) | Op::Or(b) => (b, false),
                Op::Out(b) => (b, true),
                _ => continue,
            };
            let addr = b.address;
            let (expected, seen) = if is_coil {
                (&coils, &mut seen_coils)
            } else {
                (&contacts, &mut seen_contacts)
            };
            if !expected.contains(&addr) {
                problems.push(format!(
                    "net {} step {}: {addr} not in cross reference",
                    net.number, ins.step
                ));
            }
            seen.insert(addr);

            // Level 1 uses live signals; level 2 reads F and X from their copies.
            let block = if ins.offset < end1 {
                Block::Live
            } else {
                Block::Level2Copy
            };
            let raw = u16::from_le_bytes([image.data[ins.offset + 2], image.data[ins.offset + 3]]);
            if RB2.encode(addr, block) != Some(raw) {
                problems.push(format!(
                    "net {} step {}: {addr} stored as {raw:#06x}, not in the {block:?} block",
                    net.number, ins.step
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert_eq!(
        seen_contacts, contacts,
        "contacts in cross reference never read"
    );
    assert_eq!(seen_coils, coils, "coils in cross reference never written");
}
