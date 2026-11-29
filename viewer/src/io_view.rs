//! The I/O tab: every machine input (X) and output (Y) with its symbol,
//! comment and the nets that use it, for work at the electrical cabinet.

use std::collections::BTreeSet;

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use fanuc_pmc::areas::{self, Io};
use redel_core::{Address, XrefKey};

use crate::document::Document;
use crate::theme::{self, Palette};
use crate::{fonts, xref_view};

/// One input or output.
pub struct IoRow {
    pub address: Address,
    pub io: Io,
    pub name: String,
    pub comment: String,
    pub uses: usize,
    /// Nets using it, in order, each once.
    pub nets: Vec<u32>,
}

/// All inputs and outputs that have a symbol or are used, by address.
pub fn io_rows(doc: &Document) -> Vec<IoRow> {
    let p = &doc.rom.program;
    let mut addresses: BTreeSet<Address> = p
        .symbols
        .iter()
        .map(|s| s.address)
        .filter(|a| areas::io(*a).is_some())
        .collect();
    addresses.extend(doc.xref.entries.keys().filter_map(|k| match k {
        XrefKey::Address(a) if areas::io(*a).is_some() => Some(*a),
        _ => None,
    }));
    addresses
        .into_iter()
        .map(|a| {
            let uses = doc.xref.uses_of(a);
            let mut nets: Vec<u32> = uses.iter().map(|u| u.net).collect();
            nets.dedup();
            let sym = doc.symbol(a);
            IoRow {
                address: a,
                io: areas::io(a).expect("filtered to I/O"),
                name: sym.map_or_else(String::new, |s| s.name.clone()),
                comment: sym.map_or_else(String::new, |s| s.comment.clone()),
                uses: uses.len(),
                nets,
            }
        })
        .collect()
}

pub fn io_text(io: Io) -> &'static str {
    match io {
        Io::Input => "input",
        Io::Output => "output",
    }
}

/// I/O tab state.
pub struct IoState {
    filter: String,
    inputs: bool,
    outputs: bool,
    rows: Option<Vec<IoRow>>,
}

impl Default for IoState {
    fn default() -> Self {
        Self {
            filter: String::new(),
            inputs: true,
            outputs: true,
            rows: None,
        }
    }
}

impl IoState {
    /// Forget the rows (another ROM was opened).
    pub fn reset(&mut self) {
        self.rows = None;
    }

    /// Number of inputs and outputs (all of them, whatever the filter).
    pub fn count(&mut self, doc: &Document) -> usize {
        self.rows.get_or_insert_with(|| io_rows(doc)).len()
    }
}

/// The I/O tab. Returns a use to show in the ladder, if picked.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    state: &mut IoState,
    selection: &mut Option<XrefKey>,
) -> Option<xref_view::KeyedUse> {
    let jump = xref_view::uses_side_panel(ui, doc, "io_uses", selection);
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.inputs, "Inputs (X)");
        ui.checkbox(&mut state.outputs, "Outputs (Y)");
        ui.separator();
        ui.label("Filter:");
        ui.add(
            egui::TextEdit::singleline(&mut state.filter)
                .hint_text("address, symbol or comment")
                .desired_width(220.0),
        );
        if !state.filter.is_empty() && ui.small_button("Clear").clicked() {
            state.filter.clear();
        }
    });
    let rows = state.rows.get_or_insert_with(|| io_rows(doc));
    let needle = state.filter.trim().to_uppercase();
    let shown: Vec<&IoRow> = rows
        .iter()
        .filter(|r| match r.io {
            Io::Input => state.inputs,
            Io::Output => state.outputs,
        })
        .filter(|r| {
            needle.is_empty()
                || r.address.to_string().contains(&needle)
                || r.name.to_uppercase().contains(&needle)
                || r.comment.to_uppercase().contains(&needle)
        })
        .collect();
    let unused = shown.iter().filter(|r| r.uses == 0).count();
    ui.weak(format!(
        "{} signals, {unused} of them not used in the ladder · Export menu: CSV or printable PDF",
        shown.len()
    ));

    let pal = Palette::of(ui);
    let row_height =
        ui.text_style_height(&egui::TextStyle::Monospace) + if pal.is_some() { 12.0 } else { 4.0 };
    let mut net_jump = None;
    TableBuilder::new(ui)
        .id_salt("io_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::initial(80.0).at_least(60.0))
        .column(Column::initial(56.0).at_least(40.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::initial(260.0).at_least(80.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Address", "Type", "Symbol", "Comment", "Nets"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, shown.len(), |mut row| {
                let r = shown[row.index()];
                let key = XrefKey::Address(r.address);
                row.set_selected(selection.as_ref() == Some(&key));
                // Labels take the click themselves; count it for the row.
                let mut clicked = false;
                row.col(|ui| {
                    let text = egui::RichText::new(r.address.to_string());
                    let text = if pal.is_some() {
                        text.font(fonts::bold(13.0))
                    } else {
                        text.monospace()
                    };
                    clicked |= ui.label(text).clicked();
                });
                row.col(|ui| match &pal {
                    Some(p) => {
                        let (text, fill, ink) = match r.io {
                            Io::Input => ("IN", p.input_bg, p.input_ink),
                            Io::Output => ("OUT", p.output_bg, p.output_ink),
                        };
                        clicked |= theme::chip(ui, text, fill, ink, Sense::click()).clicked();
                    }
                    None => {
                        clicked |= ui.label(io_text(r.io)).clicked();
                    }
                });
                row.col(|ui| {
                    clicked |= ui.monospace(&r.name).clicked();
                });
                row.col(|ui| {
                    clicked |= ui.label(&r.comment).clicked();
                });
                row.col(|ui| {
                    if let (Some(p), false) = (&pal, r.nets.is_empty()) {
                        // Each net a chip; a click shows that use in the ladder.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for &n in &r.nets {
                                let chip = theme::chip(
                                    ui,
                                    &format!("N{n:05}"),
                                    p.surface2,
                                    p.ink,
                                    Sense::click(),
                                )
                                .on_hover_text("Show in the ladder");
                                if chip.clicked() {
                                    let used =
                                        doc.xref.uses_of(r.address).iter().find(|u| u.net == n);
                                    net_jump = used.map(|u| (key.clone(), u.clone()));
                                }
                            }
                        });
                        return;
                    }
                    let nets: Vec<String> = r.nets.iter().map(|n| format!("N{n:05}")).collect();
                    let text = if nets.is_empty() {
                        "not used".to_string()
                    } else {
                        nets.join(" ")
                    };
                    clicked |= ui.monospace(text).clicked();
                });
                if clicked || row.response().clicked() {
                    *selection = Some(key);
                }
            });
        });
    jump.or(net_jump)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_rom_inputs_and_outputs() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
        let rows = io_rows(&doc);
        assert!(
            rows.iter()
                .all(|r| matches!(r.address.area.letter(), 'X' | 'Y'))
        );
        // Sorted, no duplicates.
        assert!(rows.windows(2).all(|w| w[0].address < w[1].address));
        // The emergency stop input, read in net 1 among others.
        let espdi = rows
            .iter()
            .find(|r| r.address == "X1008.4".parse().unwrap())
            .unwrap();
        assert_eq!((espdi.io, espdi.name.as_str()), (Io::Input, "*ESPDI"));
        assert_eq!(espdi.nets.first(), Some(&1));
        assert_eq!(
            espdi.uses,
            doc.xref.uses(&XrefKey::Address(espdi.address)).len()
        );
        assert!(rows.iter().any(|r| r.io == Io::Output && r.uses > 0));
    }
}
