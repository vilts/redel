//! Checks against the private reference ROM and printout.
//! Skipped when the files are absent (public CI).

use std::collections::BTreeMap;

use fanuc_pmc::container::{self, ContainerKind};
use fanuc_pmc::header::Header;
use fanuc_pmc::symbols;
use fanuc_printout::Printout;
use redel_core::{Address, Symbol};
use test_support::require_private;

#[test]
fn containers_hold_the_same_image() {
    let cards = container::load(&require_private!("STAR.ROM")).unwrap();
    assert_eq!(cards.kind, ContainerKind::Cards);
    assert_eq!(cards.data.len(), 0x2_0000);

    for name in ["ParamLadder.bin", "ParamLadder"] {
        let srec = container::load(&require_private!(name)).unwrap();
        assert_eq!(srec.kind, ContainerKind::SRecord, "{name}");
        assert_eq!(srec.load_address, Some(0x28_0000), "{name}");
        assert_eq!(srec.data.len(), 0xC70C, "{name}");
        assert_eq!(srec.data[..], cards.data[..0xC70C], "{name}");
    }
    // Everything after the used part is erased.
    assert!(cards.data[0xC70C..].iter().all(|&b| b == 0xFF));
}

#[test]
fn header_pointers() {
    let image = container::load(&require_private!("STAR.ROM")).unwrap();
    let h = Header::parse(&image.data).unwrap();
    assert_eq!(h.software, "407001");
    assert_eq!(h.title, 0x0500);
    assert_eq!(h.message_index, 0x0600);
    assert_eq!(h.messages, 0x0BBE..0x1000);
    assert_eq!(h.symbol_table(), 0x1000..0x3DA0);
    // A sentinel entry follows: no operand or name, comment offset = block length.
    let mut sentinel = vec![0xFF; 8];
    sentinel.extend_from_slice(&(h.comments.len() as u16).to_le_bytes());
    assert_eq!(image.data[0x3DA0..0x3DAA], sentinel[..]);
    assert_eq!((h.bit_symbols, h.byte_symbols), (1166, 2));
    assert_eq!(h.comments, 0x8A84..0x9000);
    assert_eq!(h.ladder, 0x9000..0xC70C);
}

#[test]
fn symbol_table_matches_printout() {
    let image = container::load(&require_private!("STAR.ROM")).unwrap();
    let header = Header::parse(&image.data).unwrap();
    let rom = symbols::decode(&image.data, &header).unwrap();

    let printout = Printout::from_bytes(&require_private!("PRTDAT.DMP"));
    let printed = fanuc_printout::symbols::parse(&printout).unwrap();

    assert_eq!(rom.len(), printed.len());

    let by_address = |s: &Symbol| (s.address, (s.name.clone(), s.comment.clone()));
    let rom_map: BTreeMap<Address, _> = rom.iter().map(by_address).collect();
    let printed_map: BTreeMap<Address, _> = printed.iter().map(|e| by_address(&e.symbol)).collect();
    assert_eq!(rom_map.len(), rom.len(), "duplicate addresses in ROM");

    let mut diffs = Vec::new();
    for (addr, p) in &printed_map {
        match rom_map.get(addr) {
            Some(r) if r == p => {}
            other => diffs.push(format!("{addr}: printout {p:?}, ROM {other:?}")),
        }
    }
    assert!(
        diffs.is_empty(),
        "{} differences:\n{}",
        diffs.len(),
        diffs.join("\n")
    );

    // ROM order: bit symbols sorted by address, then byte symbols.
    let bits: Vec<Address> = rom[..header.bit_symbols]
        .iter()
        .map(|s| s.address)
        .collect();
    assert!(bits.iter().all(|a| a.bit.is_some()));
    assert!(
        rom[header.bit_symbols..]
            .iter()
            .all(|s| s.address.bit.is_none())
    );
}

#[test]
fn title_matches_printout_title_page() {
    let rom = fanuc_pmc::rom::load(&require_private!("STAR.ROM")).unwrap();
    let printout = Printout::from_bytes(&require_private!("PRTDAT.DMP"));
    let page = printout.section("TITLE DATA").next().unwrap();

    // Printout lines " 1) MACHINE TOOL BUILDER NAME      <value>": value at column 36.
    let printed: Vec<String> = page
        .lines
        .iter()
        .filter(|(_, l)| {
            l.trim_start()
                .split(')')
                .next()
                .is_some_and(|n| n.trim().parse::<u32>().is_ok())
        })
        .map(|(_, l)| l.get(35..).unwrap_or("").trim().to_string())
        .collect();
    assert_eq!(printed.len(), 10);
    let decoded: Vec<&str> = rom.program.info[..10]
        .iter()
        .map(|f| f.value.as_str())
        .collect();
    assert_eq!(decoded, printed);

    assert_eq!(rom.program.info[10].value, "series 4070, edition 01");
    assert_eq!(rom.program.symbols.len(), 1168);
    assert_eq!(rom.program.nets.len(), 564);
    assert_eq!(rom.program.steps(), 3654);
}

#[test]
fn alarm_messages_belong_to_their_a_bits() {
    let rom = fanuc_pmc::rom::load(&require_private!("STAR.ROM")).unwrap();
    let p = &rom.program;
    assert_eq!(p.messages.len(), 42);
    let index = p.symbol_index();
    for m in &p.messages {
        assert_eq!(m.address.area.letter(), 'A');
        // Symbols of alarm bits are "AL" + the alarm number, and every
        // message starts with that number.
        let sym = &p.symbols[index[&m.address]];
        let number = sym.name.strip_prefix("AL").unwrap_or(&sym.name);
        assert!(
            m.text.starts_with(number),
            "{}: {} vs {}",
            m.address,
            sym.name,
            m.text
        );
    }
}
