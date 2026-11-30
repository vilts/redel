//! Graphical ladder: each net painted from its grid layout.

use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use fanuc_pmc::ladder::{format_param, numbered_resource};
use redel_core::layout::{CellKind, Diagram, FUNCTION_LINES_PER_ROW};
use redel_core::{Address, CoilKind, FunctionCall, Param, Rung, Use, UseKind, XrefKey};

use crate::document::Document;
use crate::theme::{LadderStyle as Style, Palette};
use crate::{minimap, trace, xref_view};

/// Grid cell size in points.
pub(crate) const CELL: Vec2 = vec2(84.0, 64.0);
/// Space left of the left rail, for the net number and step.
pub(crate) const MARGIN: f32 = 78.0;
/// Space above the first net.
pub(crate) const TOP: f32 = 8.0;
/// Space below each net.
pub(crate) const GAP: f32 = 16.0;
/// Room right of the right rail for coil comments.
const COMMENT_WIDTH: f32 = 280.0;
/// Distance of a symbol's name and address from the middle of its row.
const LABEL_OFFSET: f32 = 11.0;
/// Starting width of the uses panel.
const USES_WIDTH: f32 = 320.0;
/// Contact and coil half-width.
const SYMBOL_HALF: f32 = 7.0;

/// A label of the ladder, with the style's letter spacing.
fn label(
    p: &egui::Painter,
    s: &Style,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: &egui::FontId,
    color: egui::Color32,
) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            extra_letter_spacing: s.label_spacing,
            color,
            ..Default::default()
        },
    );
    let galley = p.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
}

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

    /// Net `number`'s drawing.
    pub fn net(&self, number: u32) -> Option<&NetDrawing> {
        self.nets.iter().find(|n| n.number == number)
    }

    /// Index of the net at content height `y` (clamped to the ladder).
    pub fn net_at_height(&self, y: f32) -> Option<&NetDrawing> {
        self.nets.get(self.net_at(y))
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
    /// Current scroll position, kept for the back/forward history.
    pub offset: f32,
    /// Height of the visible part of the ladder, for the minimap.
    pub view_height: f32,
    /// The minimap's picture of the ladder, made once per size and theme.
    pub minimap: Option<minimap::Cache>,
    /// Element the context menu is open for.
    context: Option<XrefKey>,
    /// Net of the use the pointer is over in the uses panel, this frame.
    pub hovered_use: Option<xref_view::KeyedUse>,
    /// Set when a jump to a net was asked for this frame.
    pub jumped: bool,
    /// Width of the uses panel last frame; 0 before the first.
    uses_width: f32,
    /// Whether the scroll area has laid out this ladder yet. Until it has,
    /// it judges offsets by the content height it last saw (kept across
    /// sessions), so a jump past that springs back as overscroll.
    laid_out: bool,
}

impl LadderState {
    /// Show net `number` a third of the way down the view, so what leads
    /// up to it stays in sight (a navigation step for the history).
    pub fn jump(&mut self, layout: &LadderLayout, number: u32) {
        self.jump_within(layout, number, 0.0);
    }

    /// Show use `u` of `key` with its own row a third of the way down the
    /// view, which matters in tall nets.
    pub fn jump_to_use(&mut self, doc: &Document, layout: &LadderLayout, key: &XrefKey, u: &Use) {
        let y = use_row(doc, layout, key, u).map_or(0.0, |row| (f32::from(row) + 0.5) * CELL.y);
        self.jump_within(layout, u.net, y);
    }

    /// Put height `y` within net `number` a third of the way down the view.
    fn jump_within(&mut self, layout: &LadderLayout, number: u32, y: f32) {
        self.goto = number;
        self.scroll_to = layout
            .top_of(number)
            .map(|top| (top + y - self.view_height / 3.0).max(0.0));
        self.jumped = true;
    }

    /// Show the top of the ladder, e.g. for a newly opened file.
    pub fn scroll_to_top(&mut self) {
        self.scroll_to = Some(0.0);
    }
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
    /// Nets with a match, in order.
    pub fn hits(&self) -> &[u32] {
        &self.hits
    }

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

/// Grid row of use `u` of `key` in its net's diagram: the contact's or
/// coil's row, or the function box line of a parameter. Uses are matched
/// to cells by address and kind; repeats within a net in step order.
pub fn use_row(doc: &Document, layout: &LadderLayout, key: &XrefKey, u: &Use) -> Option<u16> {
    let d = layout.net(u.net)?.diagram.as_ref().ok()?;
    if let UseKind::Function { index, .. } = &u.kind {
        let f = d.function.as_ref()?;
        let line = index.map_or(0, |i| i + 1);
        return Some(f.row + (line / FUNCTION_LINES_PER_ROW) as u16);
    }
    let XrefKey::Address(address) = key else {
        return None;
    };
    let coil = u.kind.writes();
    let same_kind = |k: &UseKind| k.writes() == coil;
    let earlier = doc
        .xref
        .uses(key)
        .iter()
        .filter(|o| o.net == u.net && o.step < u.step && same_kind(&o.kind))
        .count();
    d.cells
        .iter()
        .filter(|c| match c.kind {
            CellKind::Coil(b, _) => coil && b.address == *address,
            CellKind::Contact(b) => !coil && b.address == *address,
            CellKind::Wire => false,
        })
        .nth(earlier)
        .map(|c| c.row)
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
    for (i, param) in call.params.iter().enumerate() {
        let mut text = format_param(param);
        if let Some(v) = doc.param_value(call, i) {
            text = format!("{text} {v}");
        }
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
        CellKind::Contact(b) | CellKind::Coil(b, _) => bit_matches(doc, needle, b.address),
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
            state.jump(layout, state.goto);
        }
        ui.separator();
        if let Some(net) = find_bar(ui, doc, layout, &mut state.find) {
            state.jump(layout, net);
        }
        ui.separator();
        ui.weak(format!(
            "{net_count} nets · click an element to see where it is used"
        ));
    });
    ui.separator();

    // Updates the find hits first so the minimap shows the current ones.
    state.find.update(doc, layout);
    // In a view wider than the ladder, the sheet, the minimap and the uses
    // panel stay together in the middle: the free room goes half right of
    // the uses panel, half left of the sheet. The uses panel's width is
    // last frame's, as it is resizable.
    let uses_width = if state.uses_width > 0.0 {
        state.uses_width
    } else {
        USES_WIDTH
    };
    let pad = ((ui.available_width() - uses_width - minimap::WIDTH - layout.size.x) / 2.0)
        .floor()
        .max(0.0);
    if pad > 0.0 {
        let fill = Palette::of(ui).map_or(Color32::TRANSPARENT, |p| p.bg);
        egui::Panel::right("ladder_pad")
            .resizable(false)
            .exact_size(pad)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(fill))
            .show(ui, |_| {});
    }

    // Always there, empty with nothing selected, so the ladder does not
    // move when the selection comes and goes. Set again by the panel while
    // the pointer is over a use.
    state.hovered_use = None;
    let mut close = false;
    let panel = egui::Panel::right("ladder_uses")
        .resizable(true)
        .default_size(USES_WIDTH)
        .show(ui, |ui| match selection.clone() {
            Some(key) => {
                if let Some((k, u)) =
                    xref_view::uses_panel(ui, doc, &key, &mut close, &mut state.hovered_use)
                {
                    state.jump_to_use(doc, layout, &k, &u);
                }
            }
            None => {
                ui.add_space(8.0);
                ui.weak("Click a contact, coil or function parameter to see where it is used.");
            }
        });
    let width = panel.response.rect.width();
    if (width - state.uses_width).abs() > 0.5 {
        state.uses_width = width;
        ui.ctx().request_repaint();
    }
    if close {
        *selection = None;
    }

    egui::Panel::right("ladder_minimap")
        .resizable(false)
        .exact_size(minimap::WIDTH)
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            minimap::show(ui, doc, layout, state, selection.as_ref())
        });

    let mut area = egui::ScrollArea::both()
        .id_salt("ladder")
        .auto_shrink(false);
    // Wait one frame for the scroll area to see this ladder's height.
    if state.laid_out {
        if let Some(y) = state.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
    } else {
        ui.ctx().request_repaint();
    }
    area.show_viewport(ui, |ui, viewport| {
        state.offset = viewport.min.y;
        state.view_height = viewport.height();
        // Against the minimap when the view is wider than the ladder.
        let width = layout.size.x.max(ui.available_width());
        let (rect, response) = ui.allocate_exact_size(vec2(width, layout.size.y), Sense::click());
        let origin = rect.min + vec2(width - layout.size.x, 0.0);
        let painter = ui.painter_at(rect);
        let style = Style::new(ui);
        if let Some(pal) = &style.modern {
            paint_sheet(&painter, pal, origin, layout);
        }

        // Power rails, unbroken from the first net to the last. Clipped to
        // the view: lines tens of thousands of points long are not drawn.
        let clip = painter.clip_rect();
        let (y0, y1) = (
            (origin.y + TOP).max(clip.top() - 10.0),
            (origin.y + layout.size.y - GAP).min(clip.bottom() + 10.0),
        );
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
            hovered_net: state.hovered_use.as_ref().map(|(_, u)| u.net),
            rail_width: layout.rail_width,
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
        // Double-click: go to the (first) coil that sets the element.
        if response.double_clicked() {
            if let Some(key) = &hovered {
                if let Some(u) = trace::coils(doc, key).first() {
                    state.jump_to_use(doc, layout, key, u);
                }
            }
        }
        // Right-click: where it is set, and its uses.
        if response.secondary_clicked() {
            state.context = hovered.clone();
            *selection = hovered.clone();
        }
        let mut pick = None;
        if let Some(key) = state.context.clone() {
            response.context_menu(|ui| pick = trace::menu(ui, doc, &key));
        }
        match pick {
            Some(trace::Pick::Use(key, u)) => {
                state.jump_to_use(doc, layout, &key, &u);
                *selection = Some(key);
            }
            Some(trace::Pick::Uses(key)) => *selection = Some(key),
            None => {}
        }
        if let Some(key) = hovered {
            response.on_hover_ui_at_pointer(|ui| xref_view::key_summary(ui, doc, &key));
        }
    });
    state.laid_out = true;
}

/// Draw net `number` of `layout` on its own, rails included, with
/// tooltips but no selection (the Compare tab's side-by-side view).
pub fn show_net(ui: &mut egui::Ui, doc: &Document, layout: &LadderLayout, number: u32) {
    let Some(net) = layout.net(number) else {
        ui.weak(format!("Net {number} not found"));
        return;
    };
    let size = vec2(
        MARGIN + layout.rail_width + COMMENT_WIDTH,
        net.height - GAP / 2.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let style = Style::new(ui);
    let height = net.height - GAP;
    for x in [
        rect.left() + MARGIN,
        rect.left() + MARGIN + layout.rail_width,
    ] {
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.top() + height)],
            style.rail,
        );
    }
    let ctx = Paint {
        p: &painter,
        s: &style,
        doc,
        pointer: response.hover_pos(),
        selected: None,
        find: "",
        current: None,
        hovered_net: None,
        rail_width: layout.rail_width,
    };
    if let Some(key) = paint_net(&ctx, net, rect.min) {
        response.on_hover_ui_at_pointer(|ui| xref_view::key_summary(ui, doc, &key));
    }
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
    /// Net of the use the pointer is over in the uses panel.
    hovered_net: Option<u32>,
    rail_width: f32,
}

impl Paint<'_> {
    fn found(&self, text: &str, address: Option<Address>) -> bool {
        !self.find.is_empty() && line_matches(self.doc, self.find, text, address)
    }
}

/// Paint one net; returns the cross-reference key under the pointer, if any.
fn paint_net(c: &Paint<'_>, net: &NetDrawing, top_left: Pos2) -> Option<XrefKey> {
    let (p, s, doc, pointer) = (c.p, c.s, c.doc, c.pointer);
    if c.hovered_net == Some(net.number) {
        // The use the pointer is over in the uses panel: frame the rung,
        // label and rails included, reaching halfway into the gaps.
        let r = Rect::from_min_max(
            top_left + vec2(2.0, 1.0 - GAP / 2.0),
            top_left + vec2(MARGIN + c.rail_width + 8.0, net.height - GAP / 2.0 - 1.0),
        );
        p.rect_filled(r, 4.0, s.hovered_rung);
        p.rect_stroke(r, 4.0, s.hovered_rung_border, StrokeKind::Inside);
        // The fill covers the rails; draw them again on top.
        for x in [top_left.x + MARGIN, top_left.x + MARGIN + c.rail_width] {
            p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], s.rail);
        }
    }
    if let Some(pal) = &s.modern {
        // Modern: a thin line between nets in the number column only, so
        // nothing crosses the rails.
        if net.top > TOP {
            let y = top_left.y - GAP / 2.0;
            p.line_segment(
                [
                    pos2(top_left.x + SHEET_INSET, y),
                    pos2(top_left.x + MARGIN, y),
                ],
                Stroke::new(1.0, pal.border),
            );
        }
    }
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
            CellKind::Contact(b) | CellKind::Coil(b, _) => {
                let key = XrefKey::Address(b.address);
                let under_pointer = pointer.is_some_and(|pt| r.contains(pt));
                if xref_view::selects(c.selected, &key) {
                    p.rect_filled(r.shrink(3.0), 6.0, s.selected);
                } else if under_pointer {
                    p.rect_filled(r.shrink(2.0), 4.0, s.hover);
                } else if c.found("", Some(b.address)) {
                    p.rect_filled(r.shrink(2.0), 4.0, s.found);
                }
                if under_pointer {
                    hovered = Some(key.clone());
                }
                let coil = match cell.kind {
                    CellKind::Coil(_, kind) => Some(kind),
                    _ => None,
                };
                let selected = s.modern.is_some() && xref_view::selects(c.selected, &key);
                paint_element(p, s, r, coil, b.negated, selected);
                let (name_color, address_color) = if selected {
                    (s.selected_ink, s.selected_ink)
                } else {
                    (s.text, s.label_ink)
                };
                let name = doc.symbol(b.address).map(|sym| sym.name.as_str());
                if let Some(name) = name {
                    label(
                        p,
                        s,
                        pos2(r.center().x, r.center().y - LABEL_OFFSET),
                        Align2::CENTER_BOTTOM,
                        name,
                        &s.name,
                        name_color,
                    );
                }
                label(
                    p,
                    s,
                    pos2(r.center().x, r.center().y + LABEL_OFFSET),
                    Align2::CENTER_TOP,
                    &b.address.to_string(),
                    &s.address,
                    address_color,
                );
                if coil.is_some() {
                    if let Some(c) = doc.symbol(b.address).filter(|c| !c.comment.is_empty()) {
                        label(
                            p,
                            s,
                            pos2(right + 12.0, y),
                            Align2::LEFT_CENTER,
                            &c.comment,
                            &s.comment,
                            s.label_ink,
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
        } else if let Some(pal) = &s.modern {
            p.rect_filled(body, 3.0, pal.surface2);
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
        let line_h = 24.0;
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
            if i > 0
                && key
                    .as_ref()
                    .is_some_and(|k| xref_view::selects(c.selected, k))
            {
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

/// Inset of the Modern sheet from the left of the ladder.
const SHEET_INSET: f32 = 4.0;

/// Modern: the grey ground and the white sheet the nets are drawn on.
fn paint_sheet(p: &egui::Painter, pal: &Palette, origin: Pos2, layout: &LadderLayout) {
    p.rect_filled(p.clip_rect(), 0.0, pal.bg);
    // Clipped to the view (with room for the rounded ends to stay out of
    // sight), as huge shapes are not drawn.
    let clip = p.clip_rect().expand(20.0);
    let sheet = Rect::from_min_max(
        origin + vec2(SHEET_INSET, TOP - GAP / 2.0),
        origin + vec2(layout.size.x - 8.0, layout.size.y - GAP / 2.0),
    );
    let sheet = Rect::from_x_y_ranges(
        sheet.x_range(),
        sheet.top().max(clip.top())..=sheet.bottom().min(clip.bottom()),
    );
    p.rect_filled(sheet, 10.0, pal.surface);
    p.rect_stroke(
        sheet,
        10.0,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
}

/// A contact `-| |-` / `-|/|-` or a coil `-( )-` across cell `r`.
/// Draw a contact, or a coil of the given kind, centred in `r`.
fn paint_element(
    p: &egui::Painter,
    s: &Style,
    r: Rect,
    kind: Option<CoilKind>,
    negated: bool,
    selected: bool,
) {
    let c = r.center();
    let coil = kind.is_some();
    // SET and RST coils carry their letter inside.
    let letter = match kind {
        Some(CoilKind::Set) => Some("S"),
        Some(CoilKind::Reset) => Some("R"),
        _ => None,
    };
    let put_letter = |color: Color32| {
        if let Some(t) = letter {
            p.text(c, Align2::CENTER_CENTER, t, s.address.clone(), color);
        }
    };
    if s.modern.is_none() {
        let (l, rt) = (c.x - SYMBOL_HALF, c.x + SYMBOL_HALF);
        p.line_segment([pos2(r.left(), c.y), pos2(l, c.y)], s.line);
        p.line_segment([pos2(rt, c.y), pos2(r.right(), c.y)], s.line);
        if coil {
            p.circle_stroke(c, SYMBOL_HALF + 1.0, s.line);
            put_letter(s.line.color);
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
        return;
    }

    // Modern: heavier plates and brackets; the wires end where they start.
    let ink = if selected {
        s.selected_ink
    } else {
        s.element.color
    };
    let stroke = Stroke::new(s.element.width, ink);
    // Low enough to clear the symbol name above and the address below.
    let half_h = 8.5;
    if coil {
        // Two arcs, `(` and `)`, of radius RAD ending at (±HALF_GAP, ±half_h).
        const RAD: f32 = 10.5;
        const HALF_GAP: f32 = 4.5;
        let alpha = (half_h / RAD).asin();
        let arc = |center_x: f32, from: f32| {
            (0..=12)
                .map(|i| {
                    let a = from + 2.0 * alpha * i as f32 / 12.0;
                    pos2(center_x + RAD * a.cos(), c.y + RAD * a.sin())
                })
                .collect::<Vec<_>>()
        };
        let left_center = c.x - HALF_GAP + RAD * alpha.cos();
        let right_center = c.x + HALF_GAP - RAD * alpha.cos();
        p.add(egui::Shape::line(
            arc(left_center, std::f32::consts::PI - alpha),
            stroke,
        ));
        p.add(egui::Shape::line(arc(right_center, -alpha), stroke));
        put_letter(ink);
        let (l, rt) = (left_center - RAD, right_center + RAD);
        p.line_segment([pos2(r.left(), c.y), pos2(l, c.y)], s.line);
        p.line_segment([pos2(rt, c.y), pos2(r.right(), c.y)], s.line);
        if negated {
            p.line_segment(
                [pos2(c.x - 4.0, c.y + 7.0), pos2(c.x + 4.0, c.y - 7.0)],
                stroke,
            );
        }
    } else {
        let (l, rt) = (c.x - SYMBOL_HALF, c.x + SYMBOL_HALF);
        p.line_segment([pos2(r.left(), c.y), pos2(l, c.y)], s.line);
        p.line_segment([pos2(rt, c.y), pos2(r.right(), c.y)], s.line);
        for x in [l, rt] {
            p.line_segment([pos2(x, c.y - half_h), pos2(x, c.y + half_h)], stroke);
        }
        if negated {
            // The slash sits between the plates.
            p.line_segment(
                [
                    pos2(l + 3.0, c.y + half_h - 1.0),
                    pos2(rt - 3.0, c.y - half_h + 1.0),
                ],
                stroke,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumping_to_a_use_puts_its_row_a_third_down() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let doc = Document::load("STAR.ROM".into(), &bytes).unwrap();
        let layout = LadderLayout::new(&doc);
        let mut state = LadderState {
            view_height: 900.0,
            ..LadderState::default()
        };
        // M83S (R530.3) deep inside the tall net 436.
        let key = XrefKey::Address("R530.3".parse().unwrap());
        let u = doc.xref.uses(&key).iter().find(|u| u.net == 436).unwrap();
        let row = use_row(&doc, &layout, &key, u).unwrap();
        assert!(row > 10, "row {row}");
        state.jump_to_use(&doc, &layout, &key, u);
        let top = layout.top_of(436).unwrap();
        let expected = top + (f32::from(row) + 0.5) * CELL.y - 300.0;
        assert_eq!(state.scroll_to, Some(expected));
        assert!(state.jumped && state.goto == 436);
    }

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

        // Uses point at their own row: R0.0 is the coil on row 0 and the
        // self-holding contact on row 1 of net 1; net 2's second coil,
        // G1008.4, is on row 1.
        let r0 = XrefKey::Address("R0.0".parse().unwrap());
        let rows: Vec<(u32, Option<u16>)> = doc
            .xref
            .uses(&r0)
            .iter()
            .filter(|u| u.net == 1)
            .map(|u| (u.step, use_row(&doc, &layout, &r0, u)))
            .collect();
        assert_eq!(rows, [(3, Some(1)), (4, Some(0))]);
        let g = XrefKey::Address("G1008.4".parse().unwrap());
        let u = doc.xref.uses(&g).iter().find(|u| u.net == 2).unwrap();
        assert_eq!(use_row(&doc, &layout, &g, u), Some(1));
        // A function parameter: D100 is ADDB's 2nd parameter in net 8, on
        // the box's second line pair (header + 1st parameter = row 0).
        let d100 = XrefKey::Address("D100".parse().unwrap());
        let u = doc.xref.uses(&d100).iter().find(|u| u.net == 8).unwrap();
        assert_eq!(use_row(&doc, &layout, &d100, u), Some(1));

        // Every use in the program, of every address and resource, finds
        // its contact, coil or function box line.
        for (key, uses) in &doc.xref.entries {
            for u in uses {
                assert!(
                    use_row(&doc, &layout, key, u).is_some(),
                    "{key:?} net {} step {}",
                    u.net,
                    u.step
                );
            }
        }

        find.query = "  ".into();
        find.update(&doc, &layout);
        assert!(find.hits.is_empty() && find.step(true).is_none());
    }
}
