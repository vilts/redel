//! The cross-reference built from the decoded ROM, compared entry by
//! entry with the printout's CROSS REFERENCE section.
//! Skipped when the private files are absent (public CI).

use fanuc_pmc::ladder::numbered_resource;
use fanuc_printout::Printout;
use fanuc_printout::xref as printed_xref;
use redel_core::{CrossReference, Use, UseKind, XrefKey};

/// Net of each use passing `filter`, one entry per use, as the printout lists them.
fn per_use(uses: &[Use], filter: impl Fn(&UseKind) -> bool) -> Vec<u32> {
    uses.iter()
        .filter(|u| filter(&u.kind))
        .map(|u| u.net)
        .collect()
}
use test_support::require_private;

#[test]
fn cross_reference_matches_printout() {
    let rom = fanuc_pmc::rom::load(&require_private!("STAR.ROM")).unwrap();
    let printout = Printout::from_bytes(&require_private!("PRTDAT.DMP"));
    let printed = printed_xref::parse(&printout).unwrap();
    let xref = CrossReference::build(&rom.program, numbered_resource);

    let mut diffs = Vec::new();
    for entry in &printed {
        let key = match &entry.key {
            printed_xref::XrefKey::Address(a) => XrefKey::Address(*a),
            printed_xref::XrefKey::Function { name, number } => XrefKey::Numbered {
                name: name.clone(),
                number: *number,
            },
        };
        let uses = xref.uses(&key);
        let contacts = per_use(uses, |k| matches!(k, UseKind::Contact { .. }));
        let coils = per_use(uses, |k| *k == UseKind::Coil);
        let functions = per_use(uses, |k| matches!(k, UseKind::Function { .. }));
        let ours = (contacts, coils, functions);
        let theirs = (
            entry.contacts.clone(),
            entry.coils.clone(),
            entry.nets.clone(),
        );
        if ours != theirs {
            diffs.push(format!(
                "{key:?} (line {}):\n  ROM      {ours:?}\n  printout {theirs:?}",
                entry.line
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "{} differences:\n{}",
        diffs.len(),
        diffs
            .iter()
            .take(15)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );

    // Nothing extra on our side.
    assert_eq!(xref.entries.len(), printed.len());
}
