//! The Compare tab: the open ROM (A) against a second one (B), net by net,
//! with both versions of a changed net drawn side by side.

use eframe::egui::{self, Color32, RichText};
use fanuc_pmc::ladder::{RB2_TABLES, mnemonic};
use redel_core::diff::{self, Edit, NetChange, SymbolChange};

use crate::document::Document;
use crate::ladder_view::{self, LadderLayout};
use crate::theme::{self, Palette};

/// A second ROM and how it differs from the open one.
pub struct Comparison {
    pub other: Document,
    layout: LadderLayout,
    pub nets: Vec<NetChange>,
    pub symbols: Vec<SymbolChange>,
    pub info: Vec<(String, Option<String>, Option<String>)>,
}

impl Comparison {
    pub fn new(doc: &Document, other: Document) -> Self {
        let (a, b) = (&doc.rom.program, &other.rom.program);
        Self {
            nets: diff::diff_nets(a, b),
            symbols: diff::diff_symbols(a, b),
            info: diff::diff_info(a, b),
            layout: LadderLayout::new(&other),
            other,
        }
    }

    /// The nets that differ.
    pub fn changes(&self) -> impl Iterator<Item = &NetChange> {
        self.nets
            .iter()
            .filter(|c| !matches!(c, NetChange::Same { .. }))
    }

    fn count(&self, f: impl Fn(&NetChange) -> bool) -> usize {
        self.nets.iter().filter(|c| f(c)).count()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Nets,
    Symbols,
    Title,
}

/// Compare tab state.
#[derive(Default)]
pub struct CompareState {
    view: View,
    /// The selected difference, an index into [`Comparison::changes`].
    selected: Option<usize>,
}

impl CompareState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What the user asked for.
pub enum Action {
    /// Pick a ROM to compare with.
    Open,
    /// End the comparison.
    Close,
    /// Show this net of the open ROM in the ladder.
    ShowNet(u32),
}

fn change_text(c: &NetChange) -> String {
    match *c {
        NetChange::Changed { a, b } if a == b => format!("N{a:05}  changed"),
        NetChange::Changed { a, b } => format!("N{a:05}  changed (B: N{b:05})"),
        NetChange::Removed { a } => format!("N{a:05}  only in A"),
        NetChange::Added { b } => format!("B: N{b:05}  only in B"),
        NetChange::Same { a, .. } => format!("N{a:05}"),
    }
}

/// The Compare tab.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    layout: &LadderLayout,
    cmp: Option<&Comparison>,
    state: &mut CompareState,
) -> Option<Action> {
    let mut action = None;
    let Some(cmp) = cmp else {
        ui.add_space(8.0);
        ui.heading("Compare with another ROM");
        ui.label(format!(
            "See which nets, symbols and title data differ between {} (A) and another \
             version of the ladder (B), e.g. before and after a change.",
            doc.file_name
        ));
        ui.add_space(6.0);
        if ui.button("Open ROM to compare…").clicked() {
            action = Some(Action::Open);
        }
        ui.weak("Or drop the file here while this tab is open.");
        return action;
    };

    let changed = cmp.count(|c| matches!(c, NetChange::Changed { .. }));
    let removed = cmp.count(|c| matches!(c, NetChange::Removed { .. }));
    let added = cmp.count(|c| matches!(c, NetChange::Added { .. }));
    ui.horizontal(|ui| {
        ui.label(format!("A: {}   B: {}", doc.file_name, cmp.other.file_name));
        if ui.button("Compare with another…").clicked() {
            action = Some(Action::Open);
        }
        if ui.button("Close comparison").clicked() {
            action = Some(Action::Close);
        }
    });
    ui.horizontal(|ui| {
        let mut tab = |ui: &mut egui::Ui, view, text: String| {
            ui.selectable_value(&mut state.view, view, text);
        };
        tab(
            ui,
            View::Nets,
            format!("Nets: {changed} changed, {removed} only in A, {added} only in B"),
        );
        tab(
            ui,
            View::Symbols,
            format!("Symbols ({})", cmp.symbols.len()),
        );
        tab(ui, View::Title, format!("Title data ({})", cmp.info.len()));
    });
    ui.separator();

    match state.view {
        View::Nets => {
            if let Some(a) = nets_view(ui, doc, layout, cmp, state) {
                action = Some(Action::ShowNet(a));
            }
        }
        View::Symbols => symbols_view(ui, cmp),
        View::Title => title_view(ui, cmp),
    }
    action
}

/// List of changed nets on the left, the selected one in detail on the
/// right. Returns a net of A to show in the ladder, if asked.
fn nets_view(
    ui: &mut egui::Ui,
    doc: &Document,
    layout: &LadderLayout,
    cmp: &Comparison,
    state: &mut CompareState,
) -> Option<u32> {
    let changes: Vec<&NetChange> = cmp.changes().collect();
    if changes.is_empty() {
        ui.label("The two ladders are the same, net for net.");
        return None;
    }
    let mut show = None;
    egui::Panel::left("compare_list")
        .resizable(true)
        .default_size(230.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("compare_list_scroll")
                .auto_shrink(false)
                .show(ui, |ui| {
                    let pal = Palette::of(ui);
                    for (i, c) in changes.iter().enumerate() {
                        let selected = state.selected == Some(i);
                        let clicked = match &pal {
                            Some(p) => change_row(ui, p, c, selected).clicked(),
                            None => {
                                let text = RichText::new(change_text(c)).monospace();
                                ui.selectable_label(selected, text).clicked()
                            }
                        };
                        if clicked {
                            state.selected = Some(i);
                        }
                    }
                });
        });

    let Some(&c) = state.selected.and_then(|i| changes.get(i)) else {
        ui.weak("Pick a net on the left to see both versions.");
        return None;
    };
    let (a, b) = match *c {
        NetChange::Changed { a, b } => (Some(a), Some(b)),
        NetChange::Removed { a } => (Some(a), None),
        NetChange::Added { b } => (None, Some(b)),
        NetChange::Same { a, b } => (Some(a), Some(b)),
    };
    egui::ScrollArea::both()
        .id_salt("compare_detail")
        .auto_shrink(false)
        .show(ui, |ui| {
            if let Some(a) = a {
                ui.horizontal(|ui| {
                    side_badge(ui, true);
                    ui.strong(format!("A: {}  N{a:05}", doc.file_name));
                    if ui.small_button("Show in ladder").clicked() {
                        show = Some(a);
                    }
                });
                ladder_view::show_net(ui, doc, layout, a);
            } else {
                ui.weak("Not in A.");
            }
            ui.add_space(8.0);
            if let Some(b) = b {
                ui.horizontal(|ui| {
                    side_badge(ui, false);
                    ui.strong(format!("B: {}  N{b:05}", cmp.other.file_name));
                });
                ladder_view::show_net(ui, &cmp.other, &cmp.layout, b);
            } else {
                ui.weak("Not in B.");
            }
            ui.add_space(8.0);
            ui.strong("Instructions (- only in A, + only in B)");
            instruction_diff(ui, doc, &cmp.other, a, b);
        });
    show
}

/// The two nets' mnemonic listings, aligned, with removed and added lines
/// marked.
fn instruction_diff(
    ui: &mut egui::Ui,
    a_doc: &Document,
    b_doc: &Document,
    a: Option<u32>,
    b: Option<u32>,
) {
    let lines = |doc: &Document, n: Option<u32>| -> Vec<String> {
        n.and_then(|n| doc.rom.program.nets.iter().find(|x| x.number == n))
            .map(|net| {
                net.instructions
                    .iter()
                    .map(|i| mnemonic(&i.op, &RB2_TABLES))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (la, lb) = (lines(a_doc, a), lines(b_doc, b));
    let pal = Palette::of(ui);
    let (removed, added) = match &pal {
        Some(p) => (p.removed_ink, p.blue),
        None => (
            Color32::from_rgb(200, 60, 60),
            Color32::from_rgb(40, 150, 60),
        ),
    };
    for e in diff::align(&la, &lb, |x, y| x == y) {
        let (text, color, fill) = match e {
            Edit::Keep(i, _) => (format!("  {}", la[i]), ui.visuals().text_color(), None),
            Edit::Delete(i) => (
                format!("- {}", la[i]),
                removed,
                pal.as_ref().map(|p| p.removed_bg),
            ),
            Edit::Insert(j) => (format!("+ {}", lb[j]), added, pal.as_ref().map(|p| p.tint)),
        };
        let label = RichText::new(text).monospace().color(color);
        match fill {
            Some(fill) => {
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(6, 1))
                    .show(ui, |ui| {
                        ui.set_min_width(360.0);
                        ui.label(label);
                    });
            }
            None => {
                ui.label(label);
            }
        }
    }
}

/// Modern: a coloured mark for the kind of change, the net, and what
/// happened to it.
fn change_row(ui: &mut egui::Ui, p: &Palette, c: &NetChange, selected: bool) -> egui::Response {
    let (mark, fill, ink, net, what) = match *c {
        NetChange::Changed { a, b } if a == b => {
            ("~", p.output_bg, p.output_ink, a, "changed".to_owned())
        }
        NetChange::Changed { a, b } => ("~", p.output_bg, p.output_ink, a, format!("B: N{b:05}")),
        NetChange::Removed { a } => ("-", p.removed_bg, p.removed_ink, a, "only in A".to_owned()),
        NetChange::Added { b } => ("+", p.tint, p.blue, b, "only in B".to_owned()),
        NetChange::Same { a, .. } => ("=", p.surface2, p.ink3, a, String::new()),
    };
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 6.0, p.tint);
        painter.rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            1.0,
            p.blue,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, 6.0, p.hover_bg);
    }
    let y = rect.center().y;
    let badge =
        egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, y), egui::vec2(22.0, 22.0));
    painter.rect_filled(badge, 6.0, fill);
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        mark,
        crate::fonts::bold(13.0),
        ink,
    );
    let prefix = if matches!(c, NetChange::Added { .. }) {
        "B: "
    } else {
        ""
    };
    painter.text(
        egui::pos2(rect.left() + 40.0, y),
        egui::Align2::LEFT_CENTER,
        format!("{prefix}N{net:05}"),
        crate::fonts::bold(13.0),
        p.ink,
    );
    painter.text(
        egui::pos2(rect.right() - 10.0, y),
        egui::Align2::RIGHT_CENTER,
        what,
        egui::FontId::proportional(12.0),
        p.ink2,
    );
    resp
}

/// Modern: a dark "A" or amber "B" square before a side's heading.
fn side_badge(ui: &mut egui::Ui, a: bool) {
    let Some(p) = Palette::of(ui) else { return };
    let (text, fill, ink) = if a {
        ("A", p.ink, p.surface)
    } else {
        ("B", p.amber, Color32::from_rgb(0x3D, 0x2A, 0x00))
    };
    theme::chip(ui, text, fill, ink, egui::Sense::hover());
}

fn symbols_view(ui: &mut egui::Ui, cmp: &Comparison) {
    if cmp.symbols.is_empty() {
        ui.label("The symbol tables are the same.");
        return;
    }
    let text = |s: &Option<redel_core::Symbol>| {
        s.as_ref().map_or_else(
            || "—".to_string(),
            |s| {
                if s.comment.is_empty() {
                    s.name.clone()
                } else {
                    format!("{}  {}", s.name, s.comment)
                }
            },
        )
    };
    egui::ScrollArea::vertical()
        .id_salt("compare_symbols")
        .auto_shrink(false)
        .show(ui, |ui| {
            egui::Grid::new("compare_symbols_grid")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    for h in ["Address", "A", "B"] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for c in &cmp.symbols {
                        ui.monospace(c.address.to_string());
                        ui.monospace(text(&c.before));
                        ui.monospace(text(&c.after));
                        ui.end_row();
                    }
                });
        });
}

fn title_view(ui: &mut egui::Ui, cmp: &Comparison) {
    if cmp.info.is_empty() {
        ui.label("The title data is the same.");
        return;
    }
    egui::Grid::new("compare_title")
        .striped(true)
        .num_columns(3)
        .show(ui, |ui| {
            for h in ["Field", "A", "B"] {
                ui.strong(h);
            }
            ui.end_row();
            for (label, a, b) in &cmp.info {
                ui.label(label);
                ui.monospace(a.as_deref().unwrap_or("—"));
                ui.monospace(b.as_deref().unwrap_or("—"));
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use redel_core::{BitOperand, Op};

    #[test]
    fn compares_the_star_rom_with_an_edited_copy() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("A.ROM".into(), &bytes).unwrap();

        // Against itself: every net the same.
        let same = Comparison::new(&doc, Document::load("B.ROM".into(), &bytes).unwrap());
        assert_eq!(same.nets.len(), 564);
        assert_eq!(same.changes().count(), 0);
        assert!(same.symbols.is_empty() && same.info.is_empty());

        // B: net 5 deleted, the first contact of net 10 inverted, and a
        // symbol renamed.
        let mut other = Document::load("B.ROM".into(), &bytes).unwrap();
        let p = &mut other.rom.program;
        p.nets.retain(|n| n.number != 5);
        let net10 = p.nets.iter_mut().find(|n| n.number == 10).unwrap();
        if let Op::Load(BitOperand { negated, .. }) = &mut net10.instructions[0].op {
            *negated = !*negated;
        } else {
            panic!("net 10 starts with a load");
        }
        p.symbols[0].name.push('X');
        let cmp = Comparison::new(&doc, other);
        let changes: Vec<NetChange> = cmp.changes().copied().collect();
        assert_eq!(
            changes,
            [
                NetChange::Removed { a: 5 },
                NetChange::Changed { a: 10, b: 10 }
            ]
        );
        assert_eq!(cmp.symbols.len(), 1);
        assert_eq!(change_text(&changes[1]), "N00010  changed");
    }
}
