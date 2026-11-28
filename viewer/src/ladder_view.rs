//! Graphical ladder: each net painted from its grid layout.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use fanuc_pmc::ladder::format_param;
use redel_core::layout::{CellKind, Diagram};
use redel_core::{BitOperand, Param, Rung};

use crate::document::Document;

/// Grid cell size in points.
const CELL: Vec2 = vec2(84.0, 48.0);
/// Space left of the left rail.
const MARGIN: f32 = 16.0;
/// Height of the net heading line.
const HEADING: f32 = 22.0;
/// Space below each net.
const GAP: f32 = 14.0;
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
}

impl LadderLayout {
    pub fn new(doc: &Document) -> Self {
        let mut top = 0.0;
        let mut width: f32 = 0.0;
        let nets = doc
            .rom
            .program
            .nets
            .iter()
            .map(|net| {
                let diagram = Rung::from_net(net)
                    .map(|r| Diagram::new(&r))
                    .map_err(|e| e.to_string());
                let rows = diagram.as_ref().map_or(1, |d| d.rows);
                let cols = diagram.as_ref().map_or(1, |d| d.cols);
                let height = HEADING + f32::from(rows) * CELL.y + GAP;
                width = width.max(MARGIN + f32::from(cols) * CELL.x + COMMENT_WIDTH);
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
            size: vec2(width, top),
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
}

pub fn show(ui: &mut egui::Ui, doc: &Document, layout: &LadderLayout, state: &mut LadderState) {
    let net_count = layout.nets.len() as u32;
    ui.horizontal(|ui| {
        ui.label("Go to net:");
        let resp = ui.add(egui::DragValue::new(&mut state.goto).range(1..=net_count.max(1)));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Go").clicked() || enter {
            state.scroll_to = layout.top_of(state.goto);
        }
        ui.weak(format!(
            "{net_count} nets · hover an element for its comment"
        ));
    });
    ui.separator();

    let mut area = egui::ScrollArea::both().auto_shrink(false);
    if let Some(y) = state.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    area.show_viewport(ui, |ui, viewport| {
        let (rect, response) = ui.allocate_exact_size(layout.size, Sense::hover());
        let origin = rect.min;
        let painter = ui.painter_at(rect);
        let style = Style::new(ui);

        let first = layout.net_at(viewport.min.y);
        let mut hovered: Option<BitOperand> = None;
        let pointer = response.hover_pos();
        for net in &layout.nets[first..] {
            if net.top > viewport.max.y {
                break;
            }
            let top_left = origin + vec2(0.0, net.top);
            if let Some(b) = paint_net(&painter, &style, doc, net, top_left, pointer) {
                hovered = Some(b);
            }
        }

        if let Some(b) = hovered {
            response.on_hover_ui_at_pointer(|ui| {
                ui.monospace(b.address.to_string());
                if let Some(s) = doc.symbol(b.address) {
                    ui.strong(&s.name);
                    if !s.comment.is_empty() {
                        ui.label(&s.comment);
                    }
                }
            });
        }
    });
}

struct Style {
    line: Stroke,
    rail: Stroke,
    text: Color32,
    weak: Color32,
    hover: Color32,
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
            hover: v.selection.bg_fill.gamma_multiply(0.5),
            small: FontId::monospace(11.0),
            heading: FontId::proportional(13.0),
        }
    }
}

/// Paint one net; returns the element under the pointer, if any.
fn paint_net(
    p: &egui::Painter,
    s: &Style,
    doc: &Document,
    net: &NetDrawing,
    top_left: Pos2,
    pointer: Option<Pos2>,
) -> Option<BitOperand> {
    p.text(
        top_left + vec2(MARGIN, 3.0),
        Align2::LEFT_TOP,
        format!("N{:05}   step {}", net.number, net.first_step),
        s.heading.clone(),
        s.weak,
    );
    let d = match &net.diagram {
        Ok(d) => d,
        Err(e) => {
            p.text(
                top_left + vec2(MARGIN, HEADING + 8.0),
                Align2::LEFT_TOP,
                format!("Cannot draw this net ({e}); see the Listing tab."),
                s.small.clone(),
                s.weak,
            );
            return None;
        }
    };

    let grid = top_left + vec2(MARGIN, HEADING);
    let cell_rect = |col: u16, row: u16| {
        Rect::from_min_size(
            grid + vec2(f32::from(col) * CELL.x, f32::from(row) * CELL.y),
            CELL,
        )
    };
    let mid_y = |row: u16| grid.y + (f32::from(row) + 0.5) * CELL.y;
    let height = f32::from(d.rows) * CELL.y;

    // Power rails.
    p.line_segment([grid, grid + vec2(0.0, height)], s.rail);
    let right = grid.x + f32::from(d.cols) * CELL.x;
    p.line_segment([pos2(right, grid.y), pos2(right, grid.y + height)], s.rail);

    let mut hovered = None;
    for cell in &d.cells {
        let r = cell_rect(cell.col, cell.row);
        let y = r.center().y;
        match cell.kind {
            CellKind::Wire => {
                p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], s.line);
            }
            CellKind::Contact(b) | CellKind::Coil(b) => {
                if pointer.is_some_and(|pt| r.contains(pt)) {
                    p.rect_filled(r.shrink(2.0), 4.0, s.hover);
                    hovered = Some(b);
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
        p.rect_stroke(body, 2.0, s.line, StrokeKind::Middle);
        for &row in &f.input_rows {
            let y = mid_y(row);
            p.line_segment([pos2(outer.left(), y), pos2(body.left(), y)], s.line);
        }
        let y0 = mid_y(f.row);
        p.line_segment([pos2(body.right(), y0), pos2(outer.right(), y0)], s.line);

        let mut lines = vec![(format!("SUB{} {}", f.call.number, f.call.name), s.text)];
        for param in &f.call.params {
            let mut text = format_param(param);
            if let Param::Address(a) = param {
                if let Some(sym) = doc.symbol(*a) {
                    text = format!("{text} {}", sym.name);
                }
            }
            lines.push((text, s.weak));
        }
        let line_h = CELL.y / 2.0 - 4.0;
        for (i, (text, color)) in lines.into_iter().enumerate() {
            p.text(
                pos2(body.left() + 6.0, body.top() + 4.0 + i as f32 * line_h),
                Align2::LEFT_TOP,
                text,
                s.small.clone(),
                color,
            );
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
