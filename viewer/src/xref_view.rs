//! Cross-reference: the uses panel and the Cross-reference tab.

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use redel_core::{Use, UseKind, XrefKey};

use crate::document::Document;

/// Short text for a key: `X1008.4` or `TMR 8`.
pub fn key_text(key: &XrefKey) -> String {
    match key {
        XrefKey::Address(a) => a.to_string(),
        XrefKey::Numbered { name, number } => format!("{name} {number}"),
    }
}

/// Address, symbol and comment, for tooltips and panel headings.
pub fn key_summary(ui: &mut egui::Ui, doc: &Document, key: &XrefKey) {
    ui.monospace(key_text(key));
    if let XrefKey::Address(a) = key {
        if let Some(s) = doc.symbol(*a) {
            ui.strong(&s.name);
            if !s.comment.is_empty() {
                ui.label(&s.comment);
            }
        }
    }
    let n = doc.xref.uses(key).len();
    ui.weak(format!("{n} use{}", if n == 1 { "" } else { "s" }));
}

fn kind_text(kind: &UseKind) -> String {
    match kind {
        UseKind::Contact { negated: false } => "contact".into(),
        UseKind::Contact { negated: true } => "contact, inverted".into(),
        UseKind::Coil => "coil".into(),
        UseKind::Function {
            number,
            name,
            index: None,
        } => format!("SUB{number} {name}"),
        UseKind::Function {
            number,
            name,
            index: Some(i),
        } => format!("SUB{number} {name}, parameter {}", i + 1),
    }
}

/// List the uses of `key`. Returns the net the user clicked, if any;
/// sets `close` when the user closes the panel.
pub fn uses_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    key: &XrefKey,
    close: &mut bool,
    hovered: &mut Option<Use>,
) -> Option<Use> {
    let mut jump = None;
    ui.horizontal(|ui| {
        ui.heading("Uses");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Close").clicked() {
                *close = true;
            }
        });
    });
    key_summary(ui, doc, key);
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("uses")
        .auto_shrink(false)
        .show(ui, |ui| {
            for u in doc.xref.uses(key) {
                let label = format!("N{:05}  step {:<5} {}", u.net, u.step, kind_text(&u.kind));
                let resp = ui
                    .selectable_label(false, egui::RichText::new(label).monospace())
                    .on_hover_text("Show this net in the ladder");
                if resp.hovered() {
                    *hovered = Some(u.clone());
                }
                if resp.clicked() {
                    jump = Some(u.clone());
                }
            }
        });
    jump
}

/// The uses panel on the right of a tab, when something is selected.
/// Returns the net the user picked, if any.
pub fn uses_side_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    id: &str,
    selection: &mut Option<XrefKey>,
) -> Option<Use> {
    let key = selection.clone()?;
    let mut jump = None;
    let mut close = false;
    egui::Panel::right(id.to_string())
        .resizable(true)
        .default_size(320.0)
        .show(ui, |ui| {
            jump = uses_panel(ui, doc, &key, &mut close, &mut None);
        });
    if close {
        *selection = None;
    }
    jump
}

/// The Cross-reference tab. Returns a net to show in the ladder, if the
/// user picked one.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    filter: &mut String,
    selection: &mut Option<XrefKey>,
) -> Option<Use> {
    let jump = uses_side_panel(ui, doc, "xref_uses", selection);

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
    let rows: Vec<(&XrefKey, usize)> = doc
        .xref
        .entries
        .iter()
        .filter(|(key, _)| {
            if needle.is_empty() || key_text(key).contains(&needle) {
                return true;
            }
            match key {
                XrefKey::Address(a) => doc.symbol(*a).is_some_and(|s| {
                    s.name.to_uppercase().contains(&needle)
                        || s.comment.to_uppercase().contains(&needle)
                }),
                XrefKey::Numbered { .. } => false,
            }
        })
        .map(|(key, uses)| (key, uses.len()))
        .collect();
    ui.weak(format!(
        "{} of {} entries · click a row to list its uses",
        rows.len(),
        doc.xref.entries.len()
    ));

    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("xref_table")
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
            body.rows(row_height, rows.len(), |mut row| {
                let (key, count) = rows[row.index()];
                row.set_selected(selection.as_ref() == Some(key));
                let symbol = match key {
                    XrefKey::Address(a) => doc.symbol(*a),
                    XrefKey::Numbered { .. } => None,
                };
                // Labels are selectable and take the click themselves, so
                // a click on the text counts for the row too.
                let mut clicked = false;
                row.col(|ui| {
                    clicked |= ui.monospace(key_text(key)).clicked();
                });
                row.col(|ui| {
                    if let Some(s) = symbol {
                        clicked |= ui.monospace(&s.name).clicked();
                    }
                });
                row.col(|ui| {
                    clicked |= ui.monospace(count.to_string()).clicked();
                });
                row.col(|ui| {
                    if let Some(s) = symbol {
                        clicked |= ui.label(&s.comment).clicked();
                    }
                });
                if clicked || row.response().clicked() {
                    *selection = Some(key.clone());
                }
            });
        });
    jump
}
