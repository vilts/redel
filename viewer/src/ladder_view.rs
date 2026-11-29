//! Graphical ladder: each net painted from its grid layout.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use fanuc_pmc::ladder::{format_param, numbered_resource};
use redel_core::layout::{CellKind, Diagram};
use redel_core::{Address, FunctionCall, Param, Rung, XrefKey};

use crate::document::Document;
use crate::xref_view;

/// Grid cell size in points.
const CELL: Vec2 = vec2(84.0, 48.0);
/// Space left of the left rail, for the net number and step.
const MARGIN: f32 = 78.0;
/// Space above the first net.
const TOP: f32 = 8.0;
/// Space below each net.
const GAP: f32 = 12.0;
/// Room right of the right rail for coil comments.
const COMMENT_WIDTH: f32 = 280.0;
/// Contact and coil half-width.
const SYMBOL_HALF: f32 = 7.0;

/// One net, laid out.
pub struct NetDrawing {
    pub number: u32,
    pub first_step: u32,
    pub diagram: Result<Diagram, String>,
    /// Top of the net in content coordinates.
    pub top: f32,
    pub height: f32,
}

/// All nets of a document, laid out once on load.
pub struct LadderLayout {
    pub nets: Vec<NetDrawing>,
    pub size: Vec2,
    /// Distance of the right rail from the left rail; the same for every
    /// net, so the rails run unbroken down the whole ladder.
    pub rail_width: f32,
}

impl LadderLayout {
    pub fn new(doc: &Document) -> Self {
        let mut diagrams: Vec<Result<Diagram, String>> = doc
            .rom
            .program
            .nets
            .iter()
            .map(|net| {
                Rung::from_net(net)
                    .map(|r| Diagram::new(&r))
                    .map_err(|e| e.to_string())
            })
            .collect();
        let rail_cols = diagrams
            .iter()
            .filter_map(|d| d.as_ref().ok().map(|d| d.cols))
            .max()
            .unwrap_or(1);
        for d in diagrams.iter_mut().flatten() {
            d.widen(rail_cols);
        }
        let rail_width = f32::from(rail_cols) * CELL.x;

        let mut top = TOP;
        let nets = doc
            .rom
            .program
            .nets
            .iter()
            .zip(diagrams)
            .map(|(net, diagram)| {
                let rows = diagram.as_ref().map_or(1, |d| d.rows);
                let height = f32::from(rows) * CELL.y + GAP;
                let drawing = NetDrawing {
                    number: net.number,
                    first_step: net.first_step().unwrap_or(0),
                    diagram,
                    top,
                    height,
                };
                top += height;
                drawing
            })
            .collect();
        Self {
            nets,
            size: vec2(MARGIN + rail_width + COMMENT_WIDTH, top),
            rail_width,
        }
    }

    /// Index of the net at content height `y`.
    fn net_at(&self, y: f32) -> usize {
        self.nets
            .partition_point(|n| n.top + n.height <= y)
            .min(self.nets.len().saturating_sub(1))
    }

    /// Content height where net `number` starts.
    pub fn top_of(&self, number: u32) -> Option<f32> {
        self.nets.iter().find(|n| n.number == number).map(|n| n.top)
    }
}

/// UI state of the ladder tab.
#[derive(Default)]
pub struct LadderState {
    pub goto: u32,
    pub scroll_to: Option<f32>,
    pub find: Find,
}

/// The ladder tab's find bar: highlights matching elements and steps
/// through the nets that contain them.
#[derive(Default)]
pub struct Find {
    pub query: String,
    /// Upper-cased query the hits were computed for.
    needle: String,
    /// Nets with at least one match, in order.
    hits: Vec<u32>,
    /// Index into `hits` of the net last jumped to.
    current: Option<usize>,
    /// Put the keyboard focus in the find field on the next frame.
    pub focus: bool,
}

impl Find {
    fn update(&mut self, doc: &Document, layout: &LadderLayout) {
        let needle = self.query.trim().to_uppercase();
        if needle == self.needle {
            return;
        }
        self.hits = if needle.is_empty() {
            Vec::new()
        } else {
            layout
                .nets
                .iter()
                .filter(|n| net_matches(doc, n, &needle))
                .map(|n| n.number)
                .collect()
        };
        self.needle = needle;
        self.current = None;
    }

    /// Step to the next (or previous) net with a match; returns its number.
    fn step(&mut self, forward: bool) -> Option<u32> {
        let n = self.hits.len();
        if n == 0 {
            return None;
        }
        let i = match (self.current, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.current = Some(i);
        Some(self.hits[i])
    }
}

/// Whether bit `a` matches: its address, symbol name or comment.
fn bit_matches(doc: &Document, needle: &str, a: Address) -> bool {
    a.to_string().contains(needle)
        || doc.symbol(a).is_some_and(|s| {
            s.name.to_uppercase().contains(needle) || s.comment.to_uppercase().contains(needle)
        })
}

/// The text lines of a function box: header, then one per parameter.
fn function_lines(doc: &Document, call: &FunctionCall) -> Vec<(String, Option<Address>)> {
    let mut lines = vec![(format!("SUB{} {}", call.number, call.name), None)];
    for param in &call.params {
        let mut text = format_param(param);
        let mut address = None;
        if let Param::Address(a) = param {
            if let Some(sym) = doc.symbol(*a) {
                text = format!("{text} {}", sym.name);
            }
            address = Some(*a);
        }
        lines.push((text, address));
    }
    lines
}

fn line_matches(doc: &Document, needle: &str, text: &str, address: Option<Address>) -> bool {
    text.to_uppercase().contains(needle) || address.is_some_and(|a| bit_matches(doc, needle, a))
}

fn net_matches(doc: &Document, net: &NetDrawing, needle: &str) -> bool {
    let Ok(d) = &net.diagram else { return false };
    d.cells.iter().any(|c| match c.kind {
        CellKind::Contact(b) | CellKind::Coil(b) => bit_matches(doc, needle, b.address),
        CellKind::Wire => false,
    }) || d.function.as_ref().is_some_and(|f| {
        function_lines(doc, &f.call)
            .iter()
            .any(|(t, a)| line_matches(doc, needle, t, *a))
    })
}

/// The find bar; returns the net to show, if the user stepped to one.
fn find_bar(
    ui: &mut egui::Ui,
    doc: &Document,
    layout: &LadderLayout,
    find: &mut Find,
) -> Option<u32> {
    ui.label("Find:");
    let resp = ui.add(
        egui::TextEdit::singleline(&mut find.query)
            .hint_text("address, symbol, comment or SUB")
            .desired_width(200.0),
    );
    if std::mem::take(&mut find.focus) {
        resp.request_focus();
    }
    find.update(doc, layout);
    let mut jump = None;
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        let back = ui.input(|i| i.modifiers.shift);
        jump = find.step(!back);
        resp.request_focus();
    }
    let any = !find.hits.is_empty();
    if ui
        .add_enabled(any, egui::Button::new("Prev"))
        .on_hover_text("Previous net (Shift+Enter)")
        .clicked()
    {
        jump = find.step(false);
    }
    if ui
        .add_enabled(any, egui::Button::new("Next"))
        .on_hover_text("Next net (Enter)")
        .clicked()
    {
        jump = find.step(true);
    }
    if !find.needle.is_empty() {
        let text = match (find.hits.len(), find.current) {
            (0, _) => "no match".to_owned(),
            (n, Some(i)) => format!("net {} of {n}", i + 1),
            (1, None) => "1 net".to_owned(),
            (n, None) => format!("{n} nets"),
        };
        ui.weak(text);
    }
    jump
}

pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    layout: &LadderLayout,
    state: &mut LadderState,
    selection: &mut Option<XrefKey>,
) {
    let net_count = layout.nets.len() as u32;
    ui.horizontal(|ui| {
        ui.label("Go to net:");
        let resp = ui.add(egui::DragValue::new(&mut state.goto).range(1..=net_count.max(1)));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Go").clicked() || enter {
            state.scroll_to = layout.top_of(state.goto);
        }
        ui.separator();
        if let Some(net) = find_bar(ui, doc, layout, &mut state.find) {
            state.goto = net;
            state.scroll_to = layout.top_of(net);
        }
        ui.separator();
        ui.weak(format!(
            "{net_count} nets · click an element to see where it is used"
        ));
    });
    ui.separator();

    if let Some(key) = selection.clone() {
        let mut close = false;
        egui::Panel::right("ladder_uses")
            .resizable(true)
            .default_size(320.0)
            .show(ui, |ui| {
                if let Some(net) = xref_view::uses_panel(ui, doc, &key, &mut close) {
                    state.goto = net;
                    state.scroll_to = layout.top_of(net);
                }
            });
        if close {
            *selection = None;
        }
    }

    let mut area = egui::ScrollArea::both()
        .id_salt("ladder")
        .auto_shrink(false);
    if let Some(y) = state.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    area.show_viewport(ui, |ui, viewport| {
        let (rect, response) = ui.allocate_exact_size(layout.size, Sense::click());
        let origin = rect.min;
        let painter = ui.painter_at(rect);
        let style = Style::new(ui);

        // Power rails, unbroken from the first net to the last.
        let (y0, y1) = (origin.y + TOP, origin.y + layout.size.y - GAP);
        for x in [origin.x + MARGIN, origin.x + MARGIN + layout.rail_width] {
            painter.line_segment([pos2(x, y0), pos2(x, y1)], style.rail);
        }

        let first = layout.net_at(viewport.min.y);
        let mut hovered: Option<XrefKey> = None;
        let pointer = response.hover_pos();
        let ctx = Paint {
            p: &painter,
            s: &style,
            doc,
            pointer,
            selected: selection.as_ref(),
            find: &state.find.needle,
            current: state.find.current.map(|i| state.find.hits[i]),
        };
        for net in &layout.nets[first..] {
            if net.top > viewport.max.y {
                break;
            }
            let top_left = origin + vec2(0.0, net.top);
            if let Some(k) = paint_net(&ctx, net, top_left) {
                hovered = Some(k);
            }
        }

        if response.clicked() {
            *selection = hovered.clone();
        }
        if let Some(key) = hovered {
            response.on_hover_ui_at_pointer(|ui| xref_view::key_summary(ui, doc, &key));
        }
    });
}

/// What every paint call needs.
struct Paint<'a> {
    p: &'a egui::Painter,
    s: &'a Style,
    doc: &'a Document,
    pointer: Option<Pos2>,
    selected: Option<&'a XrefKey>,
    /// Upper-cased find text; empty when not finding.
    find: &'a str,
    /// Net the find bar last stepped to.
    current: Option<u32>,
}

impl Paint<'_> {
    fn found(&self, text: &str, address: Option<Address>) -> bool {
        !self.find.is_empty() && line_matches(self.doc, self.find, text, address)
    }
}

struct Style {
    line: Stroke,
    rail: Stroke,
    text: Color32,
    weak: Color32,
    hover: Color32,
    selected: Color32,
    found: Color32,
    small: FontId,
    heading: FontId,
}

impl Style {
    fn new(ui: &egui::Ui) -> Self {
        let v = ui.visuals();
        let text = v.text_color();
        Self {
            line: Stroke::new(1.4, text),
            rail: Stroke::new(2.5, text),
            text,
            weak: v.weak_text_color(),
            hover: v.selection.bg_fill.gamma_multiply(0.35),
            selected: v.selection.bg_fill,
            found: Color32::from_rgba_unmultiplied(250, 190, 0, 90),
            small: FontId::monospace(11.0),
            heading: FontId::proportional(13.0),
        }
    }
}

/// Paint one net; returns the cross-reference key under the pointer, if any.
fn paint_net(c: &Paint<'_>, net: &NetDrawing, top_left: Pos2) -> Option<XrefKey> {
    let (p, s, doc, pointer) = (c.p, c.s, c.doc, c.pointer);
    // Net number and first step left of the rail, beside the first row.
    let label_y = top_left.y + CELL.y / 2.0;
    if c.current == Some(net.number) {
        // The net the find bar stepped to.
        let r = Rect::from_min_size(top_left + vec2(2.0, 4.0), vec2(MARGIN - 8.0, CELL.y - 8.0));
        p.rect_filled(r, 4.0, s.found);
    }
    p.text(
        pos2(top_left.x + 6.0, label_y - 1.0),
        Align2::LEFT_BOTTOM,
        format!("N{:05}", net.number),
        s.heading.clone(),
        s.text,
    );
    p.text(
        pos2(top_left.x + 6.0, label_y + 1.0),
        Align2::LEFT_TOP,
        format!("step {}", net.first_step),
        s.small.clone(),
        s.weak,
    );
    let d = match &net.diagram {
        Ok(d) => d,
        Err(e) => {
            p.text(
                top_left + vec2(MARGIN + 8.0, 8.0),
                Align2::LEFT_TOP,
                format!("Cannot draw this net ({e}); see the Listing tab."),
                s.small.clone(),
                s.weak,
            );
            return None;
        }
    };

    let grid = top_left + vec2(MARGIN, 0.0);
    let cell_rect = |col: u16, row: u16| {
        Rect::from_min_size(
            grid + vec2(f32::from(col) * CELL.x, f32::from(row) * CELL.y),
            CELL,
        )
    };
    let mid_y = |row: u16| grid.y + (f32::from(row) + 0.5) * CELL.y;
    let right = grid.x + f32::from(d.cols) * CELL.x;

    let mut hovered = None;
    for cell in &d.cells {
        let r = cell_rect(cell.col, cell.row);
        let y = r.center().y;
        match cell.kind {
            CellKind::Wire => {
                p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], s.line);
            }
            CellKind::Contact(b) | CellKind::Coil(b) => {
                let key = XrefKey::Address(b.address);
                let under_pointer = pointer.is_some_and(|pt| r.contains(pt));
                if c.selected == Some(&key) {
                    p.rect_filled(r.shrink(2.0), 4.0, s.selected);
                } else if under_pointer {
                    p.rect_filled(r.shrink(2.0), 4.0, s.hover);
                } else if c.found("", Some(b.address)) {
                    p.rect_filled(r.shrink(2.0), 4.0, s.found);
                }
                if under_pointer {
                    hovered = Some(key);
                }
                let coil = matches!(cell.kind, CellKind::Coil(_));
                paint_element(p, s, r, coil, b.negated);
                let name = doc.symbol(b.address).map(|sym| sym.name.as_str());
                if let Some(name) = name {
                    p.text(
                        pos2(r.center().x, r.top() + 2.0),
                        Align2::CENTER_TOP,
                        name,
                        s.small.clone(),
                        s.text,
                    );
                }
                p.text(
                    pos2(r.center().x, r.bottom() - 2.0),
                    Align2::CENTER_BOTTOM,
                    b.address.to_string(),
                    s.small.clone(),
                    s.weak,
                );
                if coil {
                    if let Some(c) = doc.symbol(b.address).filter(|c| !c.comment.is_empty()) {
                        p.text(
                            pos2(right + 10.0, y),
                            Align2::LEFT_CENTER,
                            &c.comment,
                            s.small.clone(),
                            s.weak,
                        );
                    }
                }
            }
        }
    }

    for link in &d.links {
        let x = grid.x + f32::from(link.col) * CELL.x;
        p.line_segment(
            [pos2(x, mid_y(link.top)), pos2(x, mid_y(link.bottom))],
            s.line,
        );
    }

    if let Some(f) = &d.function {
        let outer =
            cell_rect(f.col, f.row).union(cell_rect(f.col + f.cols - 1, f.row + f.rows - 1));
        let body = outer.shrink2(vec2(10.0, 6.0));
        let resource =
            numbered_resource(&f.call).map(|(name, number)| XrefKey::Numbered { name, number });
        if resource.is_some() && c.selected == resource.as_ref() {
            p.rect_filled(body, 2.0, s.selected);
        }
        p.rect_stroke(body, 2.0, s.line, StrokeKind::Middle);
        for &row in &f.input_rows {
            let y = mid_y(row);
            p.line_segment([pos2(outer.left(), y), pos2(body.left(), y)], s.line);
        }
        let y0 = mid_y(f.row);
        p.line_segment([pos2(body.right(), y0), pos2(outer.right(), y0)], s.line);

        // Header line (the instruction's numbered resource, if any), then
        // one line per parameter; address parameters are selectable.
        let line_h = CELL.y / 2.0 - 4.0;
        for (i, (text, address)) in function_lines(doc, &f.call).into_iter().enumerate() {
            let pos = pos2(body.left() + 6.0, body.top() + 4.0 + i as f32 * line_h);
            let found = c.found(&text, address);
            let color = if i == 0 { s.text } else { s.weak };
            let key = if i == 0 {
                resource.clone()
            } else {
                address.map(XrefKey::Address)
            };
            let galley = p.layout_no_wrap(text, s.small.clone(), color);
            let r = Rect::from_min_size(pos, galley.size()).expand(2.0);
            let under_pointer = key.is_some() && pointer.is_some_and(|pt| r.contains(pt));
            if i > 0 && key.is_some() && c.selected == key.as_ref() {
                p.rect_filled(r, 2.0, s.selected);
            } else if under_pointer {
                p.rect_filled(r, 2.0, s.hover);
            } else if found {
                p.rect_filled(r, 2.0, s.found);
            }
            if under_pointer {
                hovered = key;
            }
            p.galley(pos, galley, color);
        }
    }
    hovered
}

/// A contact `-| |-` / `-|/|-` or a coil `-( )-` across cell `r`.
fn paint_element(p: &egui::Painter, s: &Style, r: Rect, coil: bool, negated: bool) {
    let c = r.center();
    let (l, rt) = (c.x - SYMBOL_HALF, c.x + SYMBOL_HALF);
    p.line_segment([pos2(r.left(), c.y), pos2(l, c.y)], s.line);
    p.line_segment([pos2(rt, c.y), pos2(r.right(), c.y)], s.line);
    if coil {
        p.circle_stroke(c, SYMBOL_HALF + 1.0, s.line);
        if negated {
            p.line_segment([pos2(l, c.y + 7.0), pos2(rt, c.y - 7.0)], s.line);
        }
    } else {
        for x in [l, rt] {
            p.line_segment([pos2(x, c.y - 8.0), pos2(x, c.y + 8.0)], s.line);
        }
        if negated {
            p.line_segment(
                [pos2(l - 2.0, c.y + 7.0), pos2(rt + 2.0, c.y - 7.0)],
                s.line,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_steps_through_matching_nets() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
        let layout = LadderLayout::new(&doc);
        // A symbol name finds every net using it, the same nets as the
        // cross-reference lists.
        let mut find = Find {
            query: "*espdi".into(),
            ..Find::default()
        };
        find.update(&doc, &layout);
        let mut xref: Vec<u32> = doc
            .xref
            .uses_of("X1008.4".parse().unwrap())
            .iter()
            .map(|u| u.net)
            .collect();
        xref.dedup();
        assert_eq!(find.hits, xref);

        // Stepping wraps around in both directions.
        let first = find.step(true);
        assert_eq!(first, find.hits.first().copied());
        assert_eq!(find.step(false), find.hits.last().copied());
        assert_eq!(find.step(true), first);

        // Function names and parameters match too: D100 in nets 8-10.
        find.query = "d100".into();
        find.update(&doc, &layout);
        assert!(find.hits.starts_with(&[8, 9, 10]), "{:?}", find.hits);
        find.query = "sub36".into();
        find.update(&doc, &layout);
        assert!(find.hits.contains(&8) && find.hits.contains(&11));

        find.query = "  ".into();
        find.update(&doc, &layout);
        assert!(find.hits.is_empty() && find.step(true).is_none());
    }
}
