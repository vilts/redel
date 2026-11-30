//! Cross-reference: the uses panel and the Cross-reference tab.

use eframe::egui::{self, Color32, Sense, Stroke};
use egui_extras::{Column, TableBuilder};
use redel_core::{Use, UseKind, XrefKey};

use crate::document::Document;
use crate::fonts;
use crate::theme::Palette;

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
    let all = uses_with_bits(doc, key).len();
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    if all > n {
        ui.weak(format!(
            "{n} use{}, {} more of its bits",
            plural(n),
            all - n
        ));
    } else {
        ui.weak(format!("{n} use{}", plural(n)));
    }
    if let Some(value) = doc.key_value(key) {
        ui.label(value);
    }
    if let Some(set) = crate::trace::summary(doc, key) {
        ui.weak(set);
    }
}

pub fn kind_text(kind: &UseKind) -> String {
    match kind {
        UseKind::Contact { negated: false } => "contact".into(),
        UseKind::Contact { negated: true } => "contact, inverted".into(),
        UseKind::Coil => "coil".into(),
        UseKind::Set => "set coil".into(),
        UseKind::Reset => "reset coil".into(),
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

/// A use together with the key it is a use of (a bit, when listing the
/// uses of a byte).
pub type KeyedUse = (XrefKey, Use);

/// The uses of `key`, and for a byte address also the uses of each of its
/// bits, bit by bit. Each with the key it belongs to.
pub fn uses_with_bits<'a>(doc: &'a Document, key: &XrefKey) -> Vec<(XrefKey, &'a Use)> {
    let mut all: Vec<(XrefKey, &Use)> = doc
        .xref
        .uses(key)
        .iter()
        .map(|u| (key.clone(), u))
        .collect();
    if let XrefKey::Address(a) = key {
        for (bit, _) in crate::trace::used_bits(doc, *a) {
            let k = XrefKey::Address(bit);
            all.extend(doc.xref.uses_of(bit).iter().map(|u| (k.clone(), u)));
        }
    }
    all
}

/// Whether the selection `selected` covers `key`: the same key, or a byte
/// address and one of its bits.
pub fn selects(selected: Option<&XrefKey>, key: &XrefKey) -> bool {
    match (selected, key) {
        (Some(s), k) if s == k => true,
        (Some(XrefKey::Address(byte)), XrefKey::Address(bit)) => {
            byte.bit.is_none()
                && bit.bit.is_some()
                && byte.area == bit.area
                && byte.byte == bit.byte
        }
        _ => false,
    }
}

/// A label in the bundled bold monospace font, the size of body text.
fn bold_label(ui: &mut egui::Ui, text: &str) {
    let size = egui::TextStyle::Monospace.resolve(ui.style()).size;
    ui.label(
        egui::RichText::new(text)
            .font(crate::fonts::bold(size))
            .color(ui.visuals().strong_text_color()),
    );
}

/// List the uses of `key` (for a byte, grouped by bit after the byte's
/// own). Returns the use the user clicked, if any; sets `close` when the
/// user closes the panel.
pub fn uses_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    key: &XrefKey,
    close: &mut bool,
    hovered: &mut Option<KeyedUse>,
) -> Option<KeyedUse> {
    if let Some(pal) = Palette::of(ui) {
        return uses_panel_modern(ui, &pal, doc, key, close, hovered);
    }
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
            let mut group: Option<XrefKey> = None;
            for (k, u) in uses_with_bits(doc, key) {
                // A heading for each bit of a byte.
                if &k != key && group.as_ref() != Some(&k) {
                    ui.add_space(14.0);
                    let XrefKey::Address(bit) = &k else { continue };
                    let name = doc.symbol(*bit).map_or("", |s| s.name.as_str());
                    bold_label(ui, &format!("{bit}  {name}"));
                    ui.add_space(2.0);
                    group = Some(k.clone());
                }
                let label = format!("N{:05}  step {:<5} {}", u.net, u.step, kind_text(&u.kind));
                let resp = ui
                    .selectable_label(false, egui::RichText::new(label).monospace())
                    .on_hover_text("Show this net in the ladder");
                if resp.hovered() {
                    *hovered = Some((k.clone(), u.clone()));
                }
                if resp.clicked() {
                    jump = Some((k.clone(), u.clone()));
                }
            }
        });
    jump
}

/// Modern uses panel: the address large, then its symbol, comment and
/// what it is; a button to its coil; the uses split into written, read and
/// function boxes, for a byte grouped by bit.
fn uses_panel_modern(
    ui: &mut egui::Ui,
    pal: &Palette,
    doc: &Document,
    key: &XrefKey,
    close: &mut bool,
    hovered: &mut Option<KeyedUse>,
) -> Option<KeyedUse> {
    let mut jump = None;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(key_text(key))
                .font(fonts::bold(18.0))
                .color(pal.ink),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
    });
    if let XrefKey::Address(a) = key {
        match doc.symbol(*a) {
            Some(s) => {
                ui.label(
                    egui::RichText::new(&s.name)
                        .font(fonts::strong(15.0))
                        .color(pal.ink),
                );
                if s.comment.is_empty() {
                    ui.weak("No comment in the ROM");
                } else {
                    ui.label(&s.comment);
                }
            }
            None => {
                ui.weak("No symbol");
            }
        }
        if let Some(what) = fanuc_pmc::areas::describe(*a) {
            ui.label(egui::RichText::new(what).size(12.0).color(pal.ink2));
        }
    }
    if let Some(value) = doc.key_value(key) {
        ui.label(value);
    }
    let coils = crate::trace::coils(doc, key);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let go = egui::Button::new(egui::RichText::new("Go to coil").color(Color32::WHITE))
            .fill(pal.blue)
            .stroke(Stroke::NONE);
        if ui
            .add_enabled(!coils.is_empty(), go)
            .on_hover_text("Show the rung that sets it (or double-click it in the ladder)")
            .on_disabled_hover_text("Not set by a coil in the ladder")
            .clicked()
        {
            jump = coils.first().map(|u| (key.clone(), (*u).clone()));
        }
        if let Some(set) = crate::trace::summary(doc, key) {
            ui.label(egui::RichText::new(set).size(12.0).color(pal.ink3));
        }
    });
    ui.add_space(6.0);
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("uses")
        .auto_shrink(false)
        .show(ui, |ui| {
            let all = uses_with_bits(doc, key);
            // Groups: the key's own uses, then each bit of a byte.
            let mut groups: Vec<(XrefKey, Vec<&Use>)> = Vec::new();
            for (k, u) in all {
                match groups.last_mut() {
                    Some((g, list)) if *g == k => list.push(u),
                    _ => groups.push((k, vec![u])),
                }
            }
            for (k, uses) in groups {
                if &k != key {
                    ui.add_space(12.0);
                    let XrefKey::Address(bit) = &k else { continue };
                    let name = doc.symbol(*bit).map_or("", |s| s.name.as_str());
                    ui.label(
                        egui::RichText::new(format!("{bit}  {name}"))
                            .font(fonts::bold(13.0))
                            .color(pal.ink),
                    );
                }
                let section = |k: &UseKind| match k {
                    UseKind::Coil | UseKind::Set | UseKind::Reset => 0,
                    UseKind::Contact { .. } => 1,
                    UseKind::Function { .. } => 2,
                };
                for (i, title) in ["Written", "Read", "In function boxes"]
                    .into_iter()
                    .enumerate()
                {
                    let list: Vec<&&Use> = uses.iter().filter(|u| section(&u.kind) == i).collect();
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!("{} · {}", title.to_uppercase(), list.len()))
                            .font(fonts::strong(10.5))
                            .color(pal.ink3),
                    );
                    ui.add_space(2.0);
                    for u in list {
                        let resp = use_row(ui, pal, u).on_hover_text("Show this net in the ladder");
                        if resp.hovered() {
                            *hovered = Some((k.clone(), (*u).clone()));
                        }
                        if resp.clicked() {
                            jump = Some((k.clone(), (*u).clone()));
                        }
                    }
                }
            }
        });
    jump
}

/// One use: a mark for its kind, the net, the step and what it is.
fn use_row(ui: &mut egui::Ui, pal: &Palette, u: &Use) -> egui::Response {
    let height = 30.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 6.0, pal.surface2);
        p.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, pal.hover_frame),
            egui::StrokeKind::Inside,
        );
    }
    let y = rect.center().y;
    let mark = egui::pos2(rect.left() + 14.0, y);
    match u.kind {
        UseKind::Coil | UseKind::Set | UseKind::Reset => {
            p.rect_filled(
                egui::Rect::from_center_size(mark, egui::vec2(8.0, 8.0)),
                2.0,
                pal.amber,
            );
        }
        UseKind::Contact { .. } => {
            p.circle_stroke(mark, 4.0, Stroke::new(1.5, pal.ink2));
        }
        UseKind::Function { .. } => {
            p.rect_stroke(
                egui::Rect::from_center_size(mark, egui::vec2(9.0, 8.0)),
                1.0,
                Stroke::new(1.5, pal.ink2),
                egui::StrokeKind::Middle,
            );
        }
    }
    let x = rect.left() + 28.0;
    let net = p.layout_no_wrap(format!("N{:05}", u.net), fonts::bold(13.0), pal.ink);
    let net_w = net.size().x;
    p.galley(egui::pos2(x, y - net.size().y / 2.0), net, pal.ink);
    p.text(
        egui::pos2(x + net_w + 10.0, y),
        egui::Align2::LEFT_CENTER,
        format!("step {}", u.step),
        egui::FontId::monospace(11.5),
        pal.ink3,
    );
    let what = match &u.kind {
        UseKind::Contact { negated: true } => "contact, inverted".to_owned(),
        UseKind::Contact { negated: false } => "contact".to_owned(),
        UseKind::Coil => "coil".to_owned(),
        UseKind::Set => "set coil".to_owned(),
        UseKind::Reset => "reset coil".to_owned(),
        UseKind::Function {
            number,
            name,
            index,
        } => match index {
            Some(i) => format!("SUB{number} {name} #{}", i + 1),
            None => format!("SUB{number} {name}"),
        },
    };
    p.text(
        egui::pos2(rect.right() - 10.0, y),
        egui::Align2::RIGHT_CENTER,
        what,
        egui::FontId::proportional(12.0),
        pal.ink2,
    );
    resp
}

/// The uses panel on the right of a tab, when something is selected.
/// Returns the net the user picked, if any.
pub fn uses_side_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    id: &str,
    selection: &mut Option<XrefKey>,
) -> Option<KeyedUse> {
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
) -> Option<KeyedUse> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use redel_core::{Address, Area};

    #[test]
    fn a_byte_lists_its_own_uses_then_each_bit() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
        let byte = XrefKey::Address("R20".parse().unwrap());
        let all = uses_with_bits(&doc, &byte);
        // First the byte itself: the decoder DECB in net 171.
        assert_eq!(all[0].0, byte);
        assert_eq!(all[0].1.net, 171);
        // Then the bits, in bit order, each tagged with its own address.
        let keys: Vec<String> = all
            .iter()
            .filter(|(k, _)| *k != byte)
            .map(|(k, _)| key_text(k))
            .collect();
        assert!(keys.first().is_some_and(|k| k == "R20.0"));
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted, "grouped by bit");
        let bit_uses: usize = (0..8)
            .map(|b| {
                doc.xref
                    .uses_of(Address::bit(Area::new('R').unwrap(), 20, b))
                    .len()
            })
            .sum();
        assert_eq!(all.len(), doc.xref.uses(&byte).len() + bit_uses);

        // A selected byte covers its bits, not other bytes' bits.
        let bit = |s: &str| XrefKey::Address(s.parse().unwrap());
        assert!(selects(Some(&byte), &bit("R20.3")));
        assert!(!selects(Some(&byte), &bit("R21.3")));
        assert!(!selects(Some(&bit("R20.3")), &byte));
        assert!(selects(Some(&bit("R20.3")), &bit("R20.3")));
    }
}
