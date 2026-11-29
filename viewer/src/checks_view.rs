//! The Checks tab: places in the ladder worth a second look.

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use fanuc_pmc::areas;
use redel_core::{Address, XrefKey, checks};

use crate::document::Document;
use crate::{trace, xref_view};

/// One finding: an address, the nets involved and an optional note.
pub struct Finding {
    pub address: Address,
    pub nets: Vec<u32>,
    pub note: Option<String>,
}

/// All findings, computed once per ROM.
#[derive(Default)]
pub struct Findings {
    pub multiple_coils: Vec<Finding>,
    pub read_never_written: Vec<Finding>,
    pub unused_symbols: Vec<Finding>,
    pub without_symbol: Vec<Finding>,
}

impl Findings {
    /// Number of findings of all kinds.
    pub fn total(&self) -> usize {
        self.multiple_coils.len()
            + self.read_never_written.len()
            + self.unused_symbols.len()
            + self.without_symbol.len()
    }

    pub fn new(doc: &Document) -> Self {
        let p = &doc.rom.program;
        let plain = |(address, nets): (Address, Vec<u32>)| Finding {
            address,
            nets,
            note: None,
        };
        Self {
            multiple_coils: checks::multiple_coils(&doc.xref)
                .into_iter()
                .map(plain)
                .collect(),
            read_never_written: checks::read_never_written(&doc.xref, areas::set_outside_ladder)
                .into_iter()
                .map(|(address, nets)| Finding {
                    address,
                    nets,
                    note: trace::function_note(doc, address),
                })
                .collect(),
            unused_symbols: checks::unused_symbols(p, &doc.xref)
                .into_iter()
                .map(|s| Finding {
                    address: s.address,
                    nets: Vec::new(),
                    note: trace::function_note(doc, s.address),
                })
                .collect(),
            without_symbol: checks::without_symbol(p, &doc.xref)
                .into_iter()
                .map(plain)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Check {
    #[default]
    ReadNeverWritten,
    MultipleCoils,
    UnusedSymbols,
    WithoutSymbol,
}

/// Checks tab state.
#[derive(Default)]
pub struct ChecksState {
    check: Check,
    /// Also list bits a function instruction may write.
    with_function_written: bool,
}

/// The Checks tab. Returns a use to show in the ladder, if picked.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    findings: &Findings,
    state: &mut ChecksState,
    selection: &mut Option<XrefKey>,
) -> Option<xref_view::KeyedUse> {
    let jump = xref_view::uses_side_panel(ui, doc, "check_uses", selection);

    ui.horizontal_wrapped(|ui| {
        let mut tab = |ui: &mut egui::Ui, check, label: &str, n: usize| {
            ui.selectable_value(&mut state.check, check, format!("{label} ({n})"));
        };
        let unexplained = findings
            .read_never_written
            .iter()
            .filter(|f| f.note.is_none())
            .count();
        tab(
            ui,
            Check::ReadNeverWritten,
            "Read, never written",
            if state.with_function_written {
                findings.read_never_written.len()
            } else {
                unexplained
            },
        );
        tab(
            ui,
            Check::MultipleCoils,
            "Coil in several places",
            findings.multiple_coils.len(),
        );
        tab(
            ui,
            Check::UnusedSymbols,
            "Unused symbols",
            findings.unused_symbols.len(),
        );
        tab(
            ui,
            Check::WithoutSymbol,
            "Used without symbol",
            findings.without_symbol.len(),
        );
    });

    let (list, about): (Vec<&Finding>, &str) = match state.check {
        Check::ReadNeverWritten => (
            findings
                .read_never_written
                .iter()
                .filter(|f| state.with_function_written || f.note.is_none())
                .collect(),
            "Bits read by contacts that no coil writes (machine inputs, CNC signals and \
             parameters left out). Unless something outside the ladder sets them, they \
             never change.",
        ),
        Check::MultipleCoils => (
            findings.multiple_coils.iter().collect(),
            "Bits written by more than one coil: the last one in the scan wins.",
        ),
        Check::UnusedSymbols => (
            findings.unused_symbols.iter().collect(),
            "Symbols whose address the ladder never uses. Standard CNC signals often \
             appear here.",
        ),
        Check::WithoutSymbol => (
            findings.without_symbol.iter().collect(),
            "Addresses the ladder uses that have no symbol.",
        ),
    };
    ui.weak(about);
    if state.check == Check::ReadNeverWritten {
        let hidden = findings.read_never_written.len()
            - findings
                .read_never_written
                .iter()
                .filter(|f| f.note.is_none())
                .count();
        ui.checkbox(
            &mut state.with_function_written,
            format!("Include {hidden} bits a function instruction may write"),
        );
    }
    if list.is_empty() {
        ui.label("Nothing found.");
        return jump;
    }

    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt(("checks_table", state.check as u8))
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::initial(80.0).at_least(60.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::initial(160.0).at_least(60.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Address", "Symbol", "Nets", "Note"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, list.len(), |mut row| {
                let f = list[row.index()];
                let key = XrefKey::Address(f.address);
                row.set_selected(selection.as_ref() == Some(&key));
                // Labels take the click themselves; count it for the row.
                let mut clicked = false;
                row.col(|ui| {
                    clicked |= ui.monospace(f.address.to_string()).clicked();
                });
                row.col(|ui| {
                    if let Some(s) = doc.symbol(f.address) {
                        clicked |= ui.monospace(&s.name).clicked();
                    }
                });
                row.col(|ui| {
                    let nets: Vec<String> = f.nets.iter().map(|n| format!("N{n:05}")).collect();
                    clicked |= ui.monospace(nets.join(" ")).clicked();
                });
                row.col(|ui| {
                    if let Some(note) = &f.note {
                        clicked |= ui.weak(note).clicked();
                    }
                });
                if clicked || row.response().clicked() {
                    *selection = Some(key);
                }
            });
        });
    jump
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_rom_findings() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
        let f = Findings::new(&doc);
        assert!(f.multiple_coils.is_empty(), "every coil is written once");

        // 170 bits are read without a coil (system relays such as ZERO,
        // R9000.0, left out); 111 of them sit in a byte a function uses as
        // a parameter, and R55's are covered by a word move at R54. The
        // rest, like R70.0, nothing in the ladder writes.
        assert_eq!(f.read_never_written.len(), 170);
        let unexplained: Vec<String> = f
            .read_never_written
            .iter()
            .filter(|f| f.note.is_none())
            .map(|f| f.address.to_string())
            .collect();
        assert!(unexplained.contains(&"R70.0".to_string()));
        assert!(!unexplained.iter().any(|a| a.starts_with("R55.")));
        assert!(!unexplained.iter().any(|a| a.starts_with("R20.")));
        assert!(!unexplained.contains(&"R9000.0".to_string()));
        assert_eq!(unexplained.len(), 170 - 111 - 8);

        assert_eq!(f.unused_symbols.len(), 268);
        assert_eq!(f.without_symbol.len(), 78);
    }
}
