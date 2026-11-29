//! The viewer's two looks, each in light and dark: Classic (egui's own
//! style, as the viewer first looked) and Modern (neutral grey ground,
//! white panels, Inter and JetBrains Mono, blue selection, amber marks).
//!
//! The look is a user setting kept with egui's persisted memory; light or
//! dark follows the theme setting (System, Light or Dark) as before.

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Id, Stroke, Theme, Visuals, epaint::Shadow, vec2,
};

use crate::fonts;

/// Which look the viewer has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Modern,
    Classic,
}

impl Look {
    pub const ALL: [Look; 2] = [Look::Modern, Look::Classic];

    pub fn label(self) -> &'static str {
        match self {
            Look::Modern => "Modern",
            Look::Classic => "Classic",
        }
    }
}

/// Persisted as "is Modern", so a missing value means the default.
fn look_id() -> Id {
    Id::unique("redel_look_modern")
}

/// The current look (Modern unless the user picked Classic).
pub fn look(ctx: &egui::Context) -> Look {
    let modern = ctx.data_mut(|d| d.get_persisted::<bool>(look_id()));
    if modern == Some(false) {
        Look::Classic
    } else {
        Look::Modern
    }
}

/// Switch to `look` and remember it.
pub fn set_look(ctx: &egui::Context, look: Look) {
    ctx.data_mut(|d| d.insert_persisted(look_id(), look == Look::Modern));
    apply(ctx, look);
}

/// Install `look`'s fonts and light and dark styles.
pub fn apply(ctx: &egui::Context, look: Look) {
    fonts::install(ctx, look);
    for theme in [Theme::Light, Theme::Dark] {
        let mut style = egui::Style {
            visuals: match (look, theme) {
                (Look::Classic, Theme::Light) => Visuals::light(),
                (Look::Classic, Theme::Dark) => Visuals::dark(),
                (Look::Modern, _) => modern_visuals(&Palette::new(theme == Theme::Dark)),
            },
            ..Default::default()
        };
        if look == Look::Modern {
            let s = &mut style.spacing;
            s.item_spacing = vec2(8.0, 6.0);
            s.button_padding = vec2(10.0, 5.0);
            s.interact_size.y = 26.0;
            s.menu_margin = egui::Margin::same(8);
        }
        ctx.set_style_of(theme, style);
    }
}

/// The Modern colours for light or dark.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Ground behind sheets and cards.
    pub bg: Color32,
    /// Panels, sheets and cards.
    pub surface: Color32,
    /// Slightly darker than `surface`: stripes, buttons, a hovered rung.
    pub surface2: Color32,
    pub hover_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub ink3: Color32,
    /// Ladder wires and rails.
    pub wire: Color32,
    /// Selection: text and strokes, and the tint behind.
    pub blue: Color32,
    pub tint: Color32,
    /// Find matches.
    pub amber: Color32,
    pub found_bg: Color32,
    pub hover_frame: Color32,
    /// Badges for inputs and outputs, and removed lines in a comparison
    /// (added lines use `tint` and `blue`).
    pub input_bg: Color32,
    pub input_ink: Color32,
    pub output_bg: Color32,
    pub output_ink: Color32,
    pub removed_bg: Color32,
    pub removed_ink: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        let rgba = Color32::from_rgba_unmultiplied;
        if dark {
            Self {
                dark,
                bg: rgb(0x0E, 0x11, 0x15),
                surface: rgb(0x16, 0x1A, 0x20),
                surface2: rgb(0x1D, 0x23, 0x2B),
                hover_bg: rgb(0x25, 0x2C, 0x35),
                border: rgb(0x2B, 0x32, 0x3C),
                border_strong: rgb(0x4A, 0x53, 0x5F),
                ink: rgb(0xE7, 0xEA, 0xEE),
                ink2: rgb(0xB3, 0xBA, 0xC3),
                ink3: rgb(0x8E, 0x98, 0xA3),
                wire: rgb(0x8C, 0x96, 0xA2),
                blue: rgb(0x7A, 0xA7, 0xFF),
                tint: rgb(0x1C, 0x33, 0x58),
                amber: rgb(0xF4, 0xB6, 0x30),
                found_bg: rgba(244, 182, 48, 60),
                hover_frame: rgb(0x5B, 0x65, 0x72),
                input_bg: rgb(0x1C, 0x33, 0x58),
                input_ink: rgb(0x9D, 0xBE, 0xFF),
                output_bg: rgb(0x4A, 0x3A, 0x12),
                output_ink: rgb(0xF4, 0xCF, 0x7A),
                removed_bg: rgb(0x4A, 0x21, 0x18),
                removed_ink: rgb(0xF2, 0xA5, 0x8E),
            }
        } else {
            Self {
                dark,
                bg: rgb(0xEE, 0xF0, 0xF3),
                surface: rgb(0xFF, 0xFF, 0xFF),
                surface2: rgb(0xF5, 0xF6, 0xF8),
                hover_bg: rgb(0xE9, 0xEC, 0xF0),
                border: rgb(0xDA, 0xDE, 0xE4),
                border_strong: rgb(0xAE, 0xB6, 0xC0),
                ink: rgb(0x15, 0x18, 0x1C),
                ink2: rgb(0x45, 0x4D, 0x57),
                ink3: rgb(0x5F, 0x69, 0x74),
                wire: rgb(0x3A, 0x43, 0x50),
                blue: rgb(0x1F, 0x5F, 0xD1),
                tint: rgb(0xDC, 0xE7, 0xFB),
                amber: rgb(0xF4, 0xB6, 0x30),
                found_bg: rgba(244, 182, 48, 90),
                hover_frame: rgb(0xAE, 0xB6, 0xC0),
                input_bg: rgb(0xE3, 0xEC, 0xFC),
                input_ink: rgb(0x1F, 0x4F, 0xAE),
                output_bg: rgb(0xFD, 0xF0, 0xD2),
                output_ink: rgb(0x7A, 0x52, 0x00),
                removed_bg: rgb(0xFC, 0xE3, 0xDC),
                removed_ink: rgb(0x8A, 0x2E, 0x14),
            }
        }
    }

    /// The palette for `ui`'s theme, if the look is Modern.
    pub fn of(ui: &egui::Ui) -> Option<Self> {
        (look(ui.ctx()) == Look::Modern).then(|| Self::new(ui.visuals().dark_mode))
    }
}

fn modern_visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let radius = CornerRadius::same(6);
    v.panel_fill = p.surface;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 40 }),
    };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = p.surface2;
    v.text_edit_bg_color = Some(p.surface);
    v.faint_bg_color = p.surface2;
    v.code_bg_color = p.surface2;
    v.hyperlink_color = p.blue;
    v.selection.bg_fill = p.tint;
    v.selection.stroke = Stroke::new(1.0, p.blue);
    v.weak_text_color = Some(p.ink3);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
    w.noninteractive.corner_radius = radius;
    for (state, fill, stroke) in [
        (&mut w.inactive, p.surface2, p.border),
        (&mut w.hovered, p.hover_bg, p.border_strong),
        (&mut w.active, p.tint, p.blue),
        (&mut w.open, p.hover_bg, p.border_strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, p.ink);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    v
}

/// Colours and fonts for painting the ladder.
pub struct LadderStyle {
    pub modern: Option<Palette>,
    pub line: Stroke,
    pub rail: Stroke,
    /// Contact plates and coil brackets (Modern: a little heavier).
    pub element: Stroke,
    pub text: Color32,
    pub weak: Color32,
    pub hover: Color32,
    pub selected: Color32,
    /// Strokes and text of selected elements.
    pub selected_ink: Color32,
    pub found: Color32,
    pub hovered_rung: Color32,
    pub hovered_rung_border: Stroke,
    pub small: FontId,
    /// Symbol names on contacts and coils.
    pub name: FontId,
    /// Addresses under contacts and coils.
    pub address: FontId,
    /// Coil comments.
    pub comment: FontId,
    /// Colour of addresses and coil comments.
    pub label_ink: Color32,
    /// Extra space between the letters of those labels.
    pub label_spacing: f32,
    /// Net number.
    pub heading: FontId,
}

impl LadderStyle {
    pub fn new(ui: &egui::Ui) -> Self {
        match Palette::of(ui) {
            Some(p) => Self {
                modern: Some(p),
                line: Stroke::new(1.5, p.wire),
                rail: Stroke::new(2.0, p.wire),
                element: Stroke::new(2.0, p.ink),
                text: p.ink,
                weak: p.ink3,
                hover: p.hover_bg,
                selected: p.tint,
                selected_ink: p.blue,
                found: p.found_bg,
                hovered_rung: p.surface2,
                hovered_rung_border: Stroke::new(2.0, p.hover_frame),
                small: FontId::monospace(11.0),
                name: fonts::label_name(12.5),
                address: fonts::label(12.0),
                comment: fonts::label(12.5),
                label_ink: p.ink2,
                label_spacing: 0.2,
                heading: fonts::bold(13.0),
            },
            None => {
                let v = ui.visuals();
                let text = v.text_color();
                Self {
                    modern: None,
                    line: Stroke::new(1.4, text),
                    rail: Stroke::new(2.5, text),
                    element: Stroke::new(1.4, text),
                    text,
                    weak: v.weak_text_color(),
                    hover: v.selection.bg_fill.gamma_multiply(0.35),
                    selected: v.selection.bg_fill,
                    selected_ink: text,
                    found: Color32::from_rgba_unmultiplied(250, 190, 0, 90),
                    hovered_rung: text.gamma_multiply(0.06),
                    hovered_rung_border: Stroke::new(1.0, text.gamma_multiply(0.35)),
                    small: FontId::monospace(11.0),
                    name: FontId::monospace(11.0),
                    address: FontId::monospace(11.0),
                    comment: FontId::monospace(11.0),
                    label_ink: v.weak_text_color(),
                    label_spacing: 0.0,
                    heading: FontId::proportional(13.0),
                }
            }
        }
    }
}

/// Colours of the minimap.
pub struct MinimapStyle {
    pub background: Color32,
    pub lines: Color32,
    pub selected: Color32,
    pub found: Color32,
    pub view_fill: Color32,
    pub view_stroke: Color32,
    pub arrow: Color32,
}

impl MinimapStyle {
    /// The same tones in both looks: egui's own light or dark colours.
    pub fn new(ui: &egui::Ui) -> Self {
        let v = if ui.visuals().dark_mode {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        Self {
            background: v.extreme_bg_color,
            lines: v.weak_text_color(),
            selected: Color32::from_rgba_unmultiplied(86, 152, 242, 80),
            found: Color32::from_rgb(240, 170, 0),
            view_fill: Color32::from_rgba_unmultiplied(245, 205, 40, 120),
            view_stroke: Color32::from_rgba_unmultiplied(200, 145, 0, 230),
            arrow: v.strong_text_color(),
        }
    }
}

/// A small rounded label: `text` in `ink` on `fill`, in bold monospace.
/// Clickable when `sense` says so.
pub fn chip(
    ui: &mut egui::Ui,
    text: &str,
    fill: Color32,
    ink: Color32,
    sense: egui::Sense,
) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), fonts::bold(11.0), ink);
    let size = galley.size() + vec2(12.0, 4.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if response.hovered() && sense.senses_click() {
        fill.gamma_multiply(0.8)
    } else {
        fill
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    ui.painter().galley(rect.min + vec2(6.0, 2.0), galley, ink);
    response
}
