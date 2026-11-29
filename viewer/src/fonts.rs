//! Fonts for the two looks, and a real bold face, which egui's default
//! fonts lack.
//!
//! - Classic: egui's own fonts, with Hack Bold to match its Hack monospace.
//! - Modern: Inter for text, JetBrains Mono (regular and bold) for
//!   addresses, symbols and nets, Fira Mono for the labels in the ladder.
//!
//! Licences in `assets/fonts/`: Hack (MIT and Bitstream Vera), Inter,
//! JetBrains Mono and Fira Mono (SIL Open Font License 1.1).

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

use crate::theme::Look;

const HACK_BOLD: &[u8] = include_bytes!("../assets/fonts/Hack-Bold.ttf");
const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
const MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf");
const FIRA: &[u8] = include_bytes!("../assets/fonts/FiraMono-Regular.ttf");
const FIRA_MEDIUM: &[u8] = include_bytes!("../assets/fonts/FiraMono-Medium.ttf");

/// Bold monospace family.
const BOLD: &str = "bold";
/// Semibold text family (Modern headings and tabs; Classic: regular).
const STRONG: &str = "strong";
/// Ladder labels: addresses and comments (Classic: monospace).
const LABEL: &str = "label";
/// Ladder labels: symbol names (Classic: monospace).
const LABEL_NAME: &str = "label-name";

/// Install `look`'s font families: the default proportional and
/// monospace ones, [`bold`], [`strong`], [`label`] and [`label_name`]. Each falls back to egui's
/// fonts for characters it lacks.
pub fn install(ctx: &egui::Context, look: Look) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("Hack-Bold", HACK_BOLD),
        ("Inter", INTER),
        ("Inter-SemiBold", INTER_SEMIBOLD),
        ("JetBrainsMono", MONO),
        ("JetBrainsMono-Bold", MONO_BOLD),
        ("FiraMono", FIRA),
        ("FiraMono-Medium", FIRA_MEDIUM),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let family = |fonts: &FontDefinitions, f: FontFamily| fonts.families.get(&f).cloned();
    let mono = family(&fonts, FontFamily::Monospace).unwrap_or_default();
    let prop = family(&fonts, FontFamily::Proportional).unwrap_or_default();
    let with = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_owned()];
        v.extend(rest.iter().cloned());
        v
    };
    let (proportional, monospace, bold, strong, label, label_name) = match look {
        Look::Classic => (
            prop.clone(),
            mono.clone(),
            with("Hack-Bold", &mono),
            prop,
            mono.clone(),
            mono,
        ),
        Look::Modern => (
            with("Inter", &prop),
            with("JetBrainsMono", &mono),
            with("JetBrainsMono-Bold", &mono),
            with("Inter-SemiBold", &prop),
            with("FiraMono", &mono),
            with("FiraMono-Medium", &mono),
        ),
    };
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, monospace);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    fonts
        .families
        .insert(FontFamily::Name(STRONG.into()), strong);
    fonts.families.insert(FontFamily::Name(LABEL.into()), label);
    fonts
        .families
        .insert(FontFamily::Name(LABEL_NAME.into()), label_name);
    ctx.set_fonts(fonts);
}

/// Bold monospace at `size` points. Only valid after [`install`].
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Semibold text at `size` points (regular in the Classic look). Only
/// valid after [`install`].
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(STRONG.into()))
}

/// Ladder address and comment text at `size` points. Only valid after
/// [`install`].
pub fn label(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LABEL.into()))
}

/// Ladder symbol names at `size` points. Only valid after [`install`].
pub fn label_name(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LABEL_NAME.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_looks_lay_out_text() {
        for look in Look::ALL {
            let ctx = egui::Context::default();
            install(&ctx, look);
            // Fonts take effect on the next frame.
            // A headless frame: its texture updates are dropped on purpose.
            let frame = |f: &dyn Fn(&mut egui::Ui)| {
                ctx.run_ui(Default::default(), |ui| f(ui))
                    .textures_delta
                    .clear();
            };
            frame(&|_| {});
            frame(&|ui| {
                for font in [
                    bold(14.0),
                    strong(14.0),
                    label(14.0),
                    label_name(14.0),
                    FontId::monospace(14.0),
                ] {
                    let galley = ui.painter().layout_no_wrap(
                        "R20.0  M00M Ä".into(),
                        font,
                        egui::Color32::WHITE,
                    );
                    assert!(galley.size().x > 0.0);
                }
            });
        }
    }
}
