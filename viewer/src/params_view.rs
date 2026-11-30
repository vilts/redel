//! The Parameters tab: timer presets, keep relays and the data table from
//! a PMC parameter backup opened alongside the ROM.

use eframe::egui;
use fanuc_pmc::params::{DataType, Numbering, format_millis};
use redel_core::{Address, Area, XrefKey};

use crate::document::Document;
use crate::xref_view;

/// The Parameters tab. Returns a use to show in the ladder, if picked.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    selection: &mut Option<XrefKey>,
) -> Option<xref_view::KeyedUse> {
    let jump = xref_view::uses_side_panel(ui, doc, "params_uses", selection);
    let Some((file, params)) = &doc.params else {
        ui.add_space(8.0);
        ui.label("No PMC parameter backup loaded.");
        ui.weak(
            "Open or drop the parameter file punched out from the control (lines like \
             N60000 P25000, or N600000 P1000 on the 30i series) to see timer presets, \
             keep relays and the data table here, \
             in the ladder and in tooltips.",
        );
        return jump;
    };
    ui.weak(format!(
        "From {file} · click a timer or address to list its uses"
    ));
    let mut pick = |ui: &mut egui::Ui, text: String, key: XrefKey| {
        let selected = selection.as_ref() == Some(&key);
        if ui
            .selectable_label(selected, egui::RichText::new(text).monospace())
            .clicked()
        {
            *selection = Some(key);
        }
    };

    egui::ScrollArea::vertical()
        .id_salt("params")
        .auto_shrink(false)
        .show(ui, |ui| {
            egui::CollapsingHeader::new(format!("Timers ({})", params.count('T')))
                .default_open(true)
                .show(ui, |ui| {
                    ui.weak(match params.numbering {
                        Numbering::Rb => {
                            "Units inferred: timers 1-8 count 8 ms steps, the others 48 ms."
                        }
                        Numbering::Series30i => "Units inferred: every timer counts 8 ms steps.",
                    });
                    egui::Grid::new("timers")
                        .striped(true)
                        .num_columns(4)
                        .show(ui, |ui| {
                            for h in ["Timer", "Preset", "Stored", "Uses"] {
                                ui.strong(h);
                            }
                            ui.end_row();
                            for n in 1..=params.count('T') as u32 {
                                let Some(t) = params.timer(n) else { continue };
                                let key = XrefKey::Numbered {
                                    name: "TMR".into(),
                                    number: n,
                                };
                                let uses = doc.xref.uses(&key).len();
                                pick(ui, format!("TMR {n}"), key);
                                ui.monospace(format_millis(t.millis()));
                                ui.monospace(format!("{} × {} ms", t.raw, t.unit_ms));
                                ui.monospace(if uses == 0 {
                                    "unused".to_string()
                                } else {
                                    uses.to_string()
                                });
                                ui.end_row();
                            }
                        });
                });

            egui::CollapsingHeader::new(format!("Keep relays ({})", params.count('K')))
                .default_open(true)
                .show(ui, |ui| {
                    egui::Grid::new("keep")
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            for h in ["Byte", "Bits 7-0", "Bits set"] {
                                ui.strong(h);
                            }
                            ui.end_row();
                            let k = Area::new('K').expect("K is an area letter");
                            for (byte, v) in params.entries('K') {
                                ui.monospace(format!("K{byte}"));
                                ui.monospace(format!("{:08b}", v.value));
                                ui.horizontal(|ui| {
                                    for bit in (0..8).rev() {
                                        if v.value >> bit & 1 == 1 {
                                            let a = Address::bit(k, byte, bit);
                                            let name =
                                                doc.symbol(a).map_or("", |s| s.name.as_str());
                                            pick(ui, format!("{a} {name}"), XrefKey::Address(a));
                                        }
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });

            egui::CollapsingHeader::new(format!("Data table ({} values)", params.count('D')))
                .default_open(true)
                .show(ui, |ui| {
                    egui::Grid::new("groups")
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            for h in ["Group", "Addresses", "Type"] {
                                ui.strong(h);
                            }
                            ui.end_row();
                            for (i, g) in params.data_groups.iter().enumerate() {
                                ui.monospace((i + 1).to_string());
                                ui.monospace(format!(
                                    "D{}-D{}",
                                    g.start,
                                    g.start + g.length.max(1) - 1
                                ));
                                ui.monospace(match g.data_type {
                                    DataType::Byte => "byte",
                                    DataType::Word => "word (2 bytes)",
                                    DataType::DoubleWord => "double word (4 bytes)",
                                });
                                ui.end_row();
                            }
                        });
                    ui.add_space(8.0);
                    let mut hidden = 0;
                    egui::Grid::new("data")
                        .striped(true)
                        .num_columns(4)
                        .show(ui, |ui| {
                            for h in ["Address", "Value", "Symbol", "Uses"] {
                                ui.strong(h);
                            }
                            ui.end_row();
                            let d = Area::new('D').expect("D is an area letter");
                            for (byte, v) in params.entries('D') {
                                let a = Address::byte(d, byte);
                                let key = XrefKey::Address(a);
                                let uses = doc.xref.uses(&key).len();
                                // Zero and unused: nothing to show.
                                if v.value == 0 && uses == 0 {
                                    hidden += 1;
                                    continue;
                                }
                                pick(ui, a.to_string(), key);
                                ui.monospace(v.value.to_string());
                                ui.monospace(doc.symbol(a).map_or("", |s| s.name.as_str()));
                                ui.monospace(if uses == 0 {
                                    String::new()
                                } else {
                                    uses.to_string()
                                });
                                ui.end_row();
                            }
                        });
                    if hidden > 0 {
                        ui.weak(format!(
                            "{hidden} values that are 0 and unused are not shown."
                        ));
                    }
                });
        });
    jump
}
