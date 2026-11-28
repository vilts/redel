//! Ladder operand encoding checked against the printout's cross reference.
//! Skipped when the private files are absent (public CI).
//!
//! Until the instruction decoder exists, this scans the ladder word stream
//! for known contact/coil opcodes. The scan can mistake a SUB parameter for
//! an opcode, so a handful of operands that are not in the cross reference
//! are tolerated; every cross-reference address must still be found.

use std::collections::BTreeSet;

use fanuc_pmc::address_map::{Block, RB2};
use fanuc_pmc::container;
use fanuc_pmc::header::Header;
use fanuc_printout::Printout;
use fanuc_printout::xref::{self, XrefKey};
use redel_core::Address;
use test_support::require_private;

/// RD, RD.NOT, RD.STK, RD.NOT.STK, AND, AND.NOT, OR, OR.NOT.
const CONTACT_OPCODES: [u16; 8] = [
    0x0008, 0x0208, 0x0068, 0x0268, 0x3108, 0x3308, 0x0908, 0x0B08,
];
/// WRT.
const COIL_OPCODES: [u16; 1] = [0x0198];
const SUB: u16 = 0x8000;
const END1: u16 = 1;

fn is_opcode(w: u16) -> bool {
    CONTACT_OPCODES.contains(&w) || COIL_OPCODES.contains(&w)
}

struct Operand {
    offset: usize,
    coil: bool,
    raw: u16,
}

fn scan(image: &[u8], header: &Header) -> (Vec<Operand>, usize) {
    let words: Vec<(usize, u16)> = header
        .ladder
        .clone()
        .step_by(2)
        .map(|o| (o, u16::from_le_bytes([image[o], image[o + 1]])))
        .collect();
    let mut ops = Vec::new();
    let mut end1 = None;
    let mut i = 0;
    while i + 1 < words.len() {
        let (offset, w) = words[i];
        let next = words[i + 1].1;
        if w == SUB {
            if next == END1 && end1.is_none() {
                end1 = Some(offset);
            }
            i += 2;
        } else if is_opcode(w) && is_opcode(next) {
            // A SUB parameter that looks like an opcode, followed by the real
            // instruction (e.g. TMR timer number 8 = 0x0008, then WRT).
            i += 1;
        } else if is_opcode(w) {
            ops.push(Operand {
                offset,
                coil: COIL_OPCODES.contains(&w),
                raw: next,
            });
            i += 2;
        } else {
            i += 1;
        }
    }
    (ops, end1.expect("END1 not found"))
}

#[test]
fn ladder_operands_match_cross_reference() {
    let image = container::load(&require_private!("STAR.ROM")).unwrap();
    let header = Header::parse(&image.data).unwrap();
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
    assert_eq!(entries.iter().filter_map(|e| bit_addr(&e.key)).count(), 899);

    let (ops, end1) = scan(&image.data, &header);
    assert_eq!(end1, 0x9106);

    let mut seen_contacts = BTreeSet::new();
    let mut seen_coils = BTreeSet::new();
    let mut unknown = Vec::new();
    for op in &ops {
        let Some(addr) = RB2.decode_bit_address(op.raw) else {
            unknown.push(format!("{:#06x}: {:#06x} outside map", op.offset, op.raw));
            continue;
        };
        let expected = if op.coil { &coils } else { &contacts };
        if !expected.contains(&addr) {
            unknown.push(format!("{:#06x}: {addr} not in cross reference", op.offset));
            continue;
        }
        if op.coil {
            seen_coils.insert(addr);
        } else {
            seen_contacts.insert(addr);
        }

        // Level 1 uses live signals; level 2 reads F and X from their copies.
        let block = if op.offset < end1 {
            Block::Live
        } else {
            Block::Level2Copy
        };
        assert_eq!(
            RB2.encode(addr, block),
            Some(op.raw),
            "{:#06x}: {addr} not encoded in the {block:?} block",
            op.offset
        );
    }

    assert!(
        unknown.len() <= ops.len() / 200,
        "{} of {} operands unexplained:\n{}",
        unknown.len(),
        ops.len(),
        unknown.join("\n")
    );
    let missing_contacts: Vec<_> = contacts.difference(&seen_contacts).collect();
    let missing_coils: Vec<_> = coils.difference(&seen_coils).collect();
    assert!(
        missing_contacts.is_empty() && missing_coils.is_empty(),
        "contacts never read: {missing_contacts:?}\ncoils never written: {missing_coils:?}"
    );
}
