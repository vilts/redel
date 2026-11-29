//! The Alarms tab: message texts and the bits that raise them.

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use redel_core::XrefKey;

use crate::document::Document;
use crate::xref_view;

/// Returns a net to show in the ladder, if the user picked one.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    filter: &mut String,
    selection: &mut Option<XrefKey>,
) -> Option<xref_view::KeyedUse> {
    let jump = xref_view::uses_side_panel(ui, doc, "alarm_uses", selection);

    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("address, symbol or text")
                .desired_width(240.0),
        );
        if !filter.is_empty() && ui.small_button("Clear").clicked() {
            filter.clear();
        }
    });

    let needle = filter.trim().to_uppercase();
    let messages: Vec<_> = doc
        .rom
        .program
        .messages
        .iter()
        .filter(|m| {
            needle.is_empty()
                || m.address.to_string().contains(&needle)
                || m.text.to_uppercase().contains(&needle)
                || doc
                    .symbol(m.address)
                    .is_some_and(|s| s.name.to_uppercase().contains(&needle))
        })
        .collect();
    ui.weak(format!(
        "{} of {} messages · click a row to see where its bit is set and checked",
        messages.len(),
        doc.rom.program.messages.len()
    ));

    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("alarms_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::initial(70.0).at_least(50.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::initial(50.0).at_least(40.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Bit", "Symbol", "Uses", "Message"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, messages.len(), |mut row| {
                let m = messages[row.index()];
                let key = XrefKey::Address(m.address);
                row.set_selected(selection.as_ref() == Some(&key));
                // Labels are selectable and take the click themselves, so
                // a click on the text counts for the row too.
                let mut clicked = false;
                row.col(|ui| {
                    clicked |= ui.monospace(m.address.to_string()).clicked();
                });
                row.col(|ui| {
                    if let Some(s) = doc.symbol(m.address) {
                        clicked |= ui.monospace(&s.name).clicked();
                    }
                });
                row.col(|ui| {
                    clicked |= ui
                        .monospace(doc.xref.uses(&key).len().to_string())
                        .clicked();
                });
                row.col(|ui| {
                    clicked |= ui.monospace(&m.text).clicked();
                });
                if clicked || row.response().clicked() {
                    *selection = Some(key);
                }
            });
        });
    jump
}
