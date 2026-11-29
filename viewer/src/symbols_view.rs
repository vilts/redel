//! The Symbols tab: every symbol with its address and comment; a click
//! shows where it is used, a double-click shows it in the ladder.

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use redel_core::XrefKey;

use crate::document::Document;
use crate::{trace, xref_view};

/// Returns a use to show in the ladder, if the user picked one.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    filter: &mut String,
    selection: &mut Option<XrefKey>,
) -> Option<xref_view::KeyedUse> {
    let mut jump = xref_view::uses_side_panel(ui, doc, "symbol_uses", selection);

    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("address, symbol or comment")
                .desired_width(240.0),
        );
        if !filter.is_empty() && ui.small_button("Clear").clicked() {
            filter.clear();
        }
    });

    let needle = filter.trim().to_uppercase();
    let symbols: Vec<&redel_core::Symbol> = doc
        .rom
        .program
        .symbols
        .iter()
        .filter(|s| {
            needle.is_empty()
                || s.address.to_string().contains(&needle)
                || s.name.to_uppercase().contains(&needle)
                || s.comment.to_uppercase().contains(&needle)
        })
        .collect();
    ui.weak(format!(
        "{} of {} symbols · click a row to see where it is used, double-click to show it in the ladder",
        symbols.len(),
        doc.rom.program.symbols.len()
    ));

    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("symbols_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::initial(90.0).at_least(60.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::initial(50.0).at_least(40.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Address", "Symbol", "Uses", "Comment"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, symbols.len(), |mut row| {
                let s = symbols[row.index()];
                let key = XrefKey::Address(s.address);
                let uses = doc.xref.uses(&key);
                row.set_selected(selection.as_ref() == Some(&key));
                // Labels take the click themselves, so a click on the text
                // counts for the row too.
                let mut clicked = false;
                let mut double = false;
                let mut cell = |r: egui::Response| {
                    clicked |= r.clicked();
                    double |= r.double_clicked();
                };
                row.col(|ui| {
                    let r = ui.monospace(s.address.to_string());
                    cell(r);
                });
                row.col(|ui| {
                    let r = ui.monospace(&s.name);
                    cell(r);
                });
                row.col(|ui| {
                    let r = ui.monospace(uses.len().to_string());
                    cell(r);
                });
                row.col(|ui| {
                    let r = ui.label(&s.comment);
                    cell(r);
                });
                let r = row.response();
                if clicked || r.clicked() {
                    *selection = Some(key.clone());
                }
                if double || r.double_clicked() {
                    // The coil that sets it, else its first use.
                    let target = trace::coils(doc, &key)
                        .first()
                        .copied()
                        .or_else(|| uses.first());
                    if let Some(u) = target {
                        *selection = Some(key.clone());
                        jump = Some((key, u.clone()));
                    }
                }
            });
        });
    jump
}
