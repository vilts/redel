//! Checks against the private reference printout `PRTDAT.DMP`.
//! Skipped when the file is absent (public CI).

use std::collections::BTreeMap;

use fanuc_printout::{Printout, symbols};
use test_support::require_private;

#[test]
fn prtdat_sections() {
    let raw = require_private!("PRTDAT.DMP");
    let p = Printout::from_bytes(&raw);
    assert_eq!(
        p.section_titles(),
        [
            "TITLE DATA",
            "SYSTEM & PARAMATER",
            "SYMBOL & COMMENT",
            "LADDER DIAGRAM",
            "CROSS REFERENCE",
            "BIT ADDRESS MAP",
        ]
    );
    let count = |t| p.section(t).count();
    assert_eq!(count("SYMBOL & COMMENT"), 24);
    assert_eq!(count("LADDER DIAGRAM"), 98);
    assert_eq!(count("CROSS REFERENCE"), 80);
    assert_eq!(count("BIT ADDRESS MAP"), 213);
}

#[test]
fn prtdat_symbol_table() {
    let raw = require_private!("PRTDAT.DMP");
    let entries = symbols::parse(&Printout::from_bytes(&raw)).unwrap();

    // Numbered 1..=1168 without gaps, every entry named.
    assert_eq!(entries.len(), 1168);
    for (i, e) in entries.iter().enumerate() {
        assert_eq!(e.number as usize, i + 1, "line {}", e.line);
        assert!(!e.symbol.name.is_empty(), "line {}", e.line);
    }

    let mut per_area: BTreeMap<char, usize> = BTreeMap::new();
    for e in &entries {
        *per_area.entry(e.symbol.address.area.letter()).or_default() += 1;
    }
    let expected = [
        ('A', 65),
        ('D', 43),
        ('F', 53),
        ('G', 148),
        ('K', 31),
        ('R', 662),
        ('X', 86),
        ('Y', 80),
    ];
    assert_eq!(per_area, BTreeMap::from(expected));

    let with_comment = entries
        .iter()
        .filter(|e| !e.symbol.comment.is_empty())
        .count();
    assert_eq!(with_comment, 99);

    // Exactly two byte-address symbols, as the last two entries.
    let byte_entries: Vec<u32> = entries
        .iter()
        .filter(|e| e.symbol.address.bit.is_none())
        .map(|e| e.number)
        .collect();
    assert_eq!(byte_entries, [1167, 1168]);

    // Addresses are unique.
    let mut addrs: Vec<_> = entries.iter().map(|e| e.symbol.address).collect();
    addrs.sort();
    addrs.dedup();
    assert_eq!(addrs.len(), 1168);
}

#[test]
fn prtdat_cross_reference() {
    use fanuc_printout::xref::{self, XrefKey};

    let raw = require_private!("PRTDAT.DMP");
    let entries = xref::parse(&Printout::from_bytes(&raw)).unwrap();

    let bits = entries
        .iter()
        .filter(|e| matches!(&e.key, XrefKey::Address(a) if a.bit.is_some()))
        .count();
    let bytes = entries
        .iter()
        .filter(|e| matches!(&e.key, XrefKey::Address(a) if a.bit.is_none()))
        .count();
    let functions = entries
        .iter()
        .filter(|e| matches!(e.key, XrefKey::Function { .. }))
        .count();
    assert_eq!((bits, bytes, functions), (899, 79, 29));

    // Every entry lists at least one net, and nets are within the program.
    for e in &entries {
        let nets = e.contacts.iter().chain(&e.coils).chain(&e.nets);
        assert!(nets.clone().count() > 0, "line {}", e.line);
        assert!(
            nets.into_iter().all(|&n| (1..=564).contains(&n)),
            "line {}",
            e.line
        );
    }
}

#[test]
fn ladder_pages_parse_the_same_in_both_printouts() {
    use fanuc_printout::ladder;

    let full = ladder::parse(&Printout::from_bytes(&require_private!("PRTDAT.DMP"))).unwrap();
    let short = ladder::parse(&Printout::from_bytes(&require_private!("STAR_LADDER.TXT"))).unwrap();
    assert_eq!(full.len(), 564);
    assert_eq!(full.len(), short.len());
    // Same content; only line numbers differ between the two files.
    let content = |n: &ladder::LadderNet| {
        let cells: Vec<_> = n.cells.iter().map(|c| (c.kind, c.address)).collect();
        let boxes: Vec<_> = n
            .functions
            .iter()
            .map(|f| (f.number, f.name.clone(), f.params.clone()))
            .collect();
        (n.number, n.first_step, cells, boxes)
    };
    for (a, b) in full.iter().zip(&short) {
        assert_eq!(content(a), content(b), "net {}", a.number);
    }
}
