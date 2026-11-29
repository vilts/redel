//! Overview of the whole ladder beside its scroll bar, like an editor's
//! minimap: the ladder in miniature, the nets where the selected element
//! is used and the find matches marked, and a frame for the part on screen.
//! Click or drag to scroll there.

use eframe::egui::{
    self, Color32, ColorImage, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2,
};
use redel_core::XrefKey;
use redel_core::layout::CellKind;

use crate::document::Document;
use crate::ladder_view::{self, CELL, GAP, LadderLayout, LadderState, MARGIN, TOP};
use crate::xref_view;

/// Width of the minimap in points.
pub const WIDTH: f32 = 96.0;
/// Most the ladder is shrunk vertically when it is short.
const MAX_SCALE: f32 = 0.12;
/// Least height of a marked net, in points, so single rows stay visible.
const MARK_MIN: f32 = 3.0;
/// Width of the strip at the right edge that marks find matches.
const RULER: f32 = 6.0;
/// Half height of the arrow pointing at a hovered use.
const ARROW: f32 = 5.0;

/// The ladder drawn into a texture, for one pixel size and theme.
pub struct Cache {
    key: (usize, usize, bool),
    texture: TextureHandle,
}

pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    layout: &LadderLayout,
    state: &mut LadderState,
    selection: Option<&XrefKey>,
) {
    let full = ui.available_rect_before_wrap();
    if layout.size.y <= 0.0 || full.height() < 10.0 {
        return;
    }
    // Vertical scale: the whole ladder fits; short ladders are not stretched.
    let scale_y = (full.height() / layout.size.y).min(MAX_SCALE);
    let rect = Rect::from_min_size(full.min, vec2(full.width(), layout.size.y * scale_y));
    let response = ui.allocate_rect(full, Sense::click_and_drag());
    let painter = ui.painter_at(full);
    let v = ui.visuals();
    painter.rect_filled(full, 0.0, v.extreme_bg_color);

    // The miniature, redrawn only when its pixel size or the theme changes.
    let ppp = ui.ctx().pixels_per_point();
    let size = (
        (rect.width() * ppp).round().max(1.0) as usize,
        (rect.height() * ppp).round().max(1.0) as usize,
    );
    let key = (size.0, size.1, v.dark_mode);
    if state.minimap.as_ref().is_none_or(|c| c.key != key) {
        let image = draw(layout, size, v.weak_text_color());
        let texture = ui
            .ctx()
            .load_texture("ladder_minimap", image, TextureOptions::LINEAR);
        state.minimap = Some(Cache { key, texture });
    }
    if let Some(cache) = &state.minimap {
        painter.image(
            cache.texture.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    // Marks: the selected element's uses across the width, find matches
    // in a strip at the right edge (like an editor's overview ruler).
    let mark = |number: u32, left: f32, color: Color32| {
        if let Some(net) = layout.net(number) {
            let top = rect.top() + net.top * scale_y;
            let h = ((net.height - GAP) * scale_y).max(MARK_MIN);
            painter.rect_filled(
                Rect::from_min_max(pos2(left, top), pos2(rect.right(), top + h)),
                0.0,
                color,
            );
        }
    };
    if let Some(key) = selection {
        let selected = Color32::from_rgba_unmultiplied(86, 152, 242, 80);
        let mut last = None;
        let mut nets: Vec<u32> = xref_view::uses_with_bits(doc, key)
            .iter()
            .map(|(_, u)| u.net)
            .collect();
        nets.sort_unstable();
        for u in nets {
            if last != Some(u) {
                mark(u, rect.left(), selected);
                last = Some(u);
            }
        }
    }
    let found = Color32::from_rgb(240, 170, 0);
    for &n in state.find.hits() {
        mark(n, rect.right() - RULER, found);
    }

    // The part of the ladder on screen.
    let shown = Rect::from_min_size(
        pos2(rect.left(), rect.top() + state.offset * scale_y),
        vec2(rect.width(), (state.view_height * scale_y).max(MARK_MIN)),
    );
    painter.rect_filled(
        shown,
        2.0,
        Color32::from_rgba_unmultiplied(245, 205, 40, 120),
    );
    painter.rect_stroke(
        shown,
        2.0,
        egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 145, 0, 230)),
        egui::StrokeKind::Inside,
    );

    // The use the pointer is over in the uses panel: an arrow at its row.
    let hovered = state.hovered_use.as_ref();
    let at = hovered.and_then(|(k, u)| {
        let net = layout.net(u.net)?;
        let row = ladder_view::use_row(doc, layout, k, u);
        Some(net.top + (f32::from(row.unwrap_or(0)) + 0.5) * CELL.y)
    });
    if let Some(at) = at {
        let y = rect.top() + at * scale_y;
        let x = rect.left() + 1.0;
        let color = v.strong_text_color();
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(x, y - ARROW),
                pos2(x + 1.6 * ARROW, y),
                pos2(x, y + ARROW),
            ],
            color,
            egui::Stroke::NONE,
        ));
        painter.line_segment(
            [pos2(x + 1.6 * ARROW, y), pos2(rect.right(), y)],
            egui::Stroke::new(1.0, color),
        );
    }

    // Click or drag: centre the view there. Hover: which net.
    let content_y = |y: f32| ((y - rect.top()) / scale_y).clamp(0.0, layout.size.y);
    if let Some(p) = response.interact_pointer_pos() {
        if response.is_pointer_button_down_on() {
            let y = content_y(p.y) - state.view_height / 2.0;
            state.scroll_to = Some(y.max(0.0));
        }
    }
    if let Some(p) = response.hover_pos() {
        if p.y <= rect.bottom() {
            if let Some(net) = layout.net_at_height(content_y(p.y)) {
                response.on_hover_text_at_pointer(format!("N{:05}", net.number));
            }
        }
    }
}

/// Draw the ladder at `size` pixels: rails, wires, contacts, coils and
/// function boxes as small marks.
fn draw(layout: &LadderLayout, size: (usize, usize), weak: Color32) -> ColorImage {
    let (w, h) = size;
    let mut image = ColorImage::filled([w, h], Color32::TRANSPARENT);
    let sx = w as f32 / layout.size.x;
    let sy = h as f32 / layout.size.y;
    let wire = weak.gamma_multiply(0.35);
    let element = weak.gamma_multiply(0.7);
    let boxes = weak.gamma_multiply(0.25);

    // Fill content rectangle (x0, y0)-(x1, y1), at least one pixel each way.
    let mut fill = |x0: f32, y0: f32, x1: f32, y1: f32, c: Color32| {
        let px0 = ((x0 * sx).floor().max(0.0) as usize).min(w - 1);
        let py0 = ((y0 * sy).floor().max(0.0) as usize).min(h - 1);
        let px1 = ((x1 * sx).ceil() as usize).clamp(px0 + 1, w);
        let py1 = ((y1 * sy).ceil() as usize).clamp(py0 + 1, h);
        for y in py0..py1 {
            for x in px0..px1 {
                image.pixels[y * w + x] = c;
            }
        }
    };

    let rail_px = 1.0 / sx;
    for x in [MARGIN, MARGIN + layout.rail_width] {
        fill(x, TOP, x + rail_px, layout.size.y - GAP, wire);
    }
    for net in &layout.nets {
        let Ok(d) = &net.diagram else { continue };
        let cell_x = |col: u16| MARGIN + f32::from(col) * CELL.x;
        let row_y = |row: u16| net.top + f32::from(row) * CELL.y;
        if let Some(f) = &d.function {
            fill(
                cell_x(f.col) + 10.0,
                row_y(f.row) + 6.0,
                cell_x(f.col + f.cols) - 10.0,
                row_y(f.row + f.rows) - 6.0,
                boxes,
            );
        }
        for cell in &d.cells {
            let (x0, x1) = (cell_x(cell.col), cell_x(cell.col + 1));
            let mid = row_y(cell.row) + CELL.y / 2.0;
            match cell.kind {
                CellKind::Wire => fill(x0, mid, x1, mid, wire),
                CellKind::Contact(_) | CellKind::Coil(_) => {
                    fill(x0, mid, x1, mid, wire);
                    let c = (x0 + x1) / 2.0;
                    fill(c - 14.0, mid - 12.0, c + 14.0, mid + 12.0, element);
                }
            }
        }
        for link in &d.links {
            let x = cell_x(link.col);
            let (top, bottom) = (
                row_y(link.top) + CELL.y / 2.0,
                row_y(link.bottom) + CELL.y / 2.0,
            );
            fill(x, top, x + rail_px, bottom, wire);
        }
    }
    image
}
