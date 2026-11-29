//! Extra fonts: a real bold face, which egui's default fonts lack.
//!
//! Hack Bold (`assets/fonts/Hack-Bold.ttf`) matches the Hack monospace
//! font egui already uses. Licence: `assets/fonts/Hack-LICENSE.md` (MIT
//! and Bitstream Vera).

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

const HACK_BOLD: &[u8] = include_bytes!("../assets/fonts/Hack-Bold.ttf");

/// Name of the bold font family.
const BOLD: &str = "bold";

/// Register the bold family: Hack Bold, then the regular monospace fonts
/// for characters it lacks.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Hack-Bold".to_owned(),
        Arc::new(FontData::from_static(HACK_BOLD)),
    );
    let mut bold = vec!["Hack-Bold".to_owned()];
    bold.extend(
        fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);
}

/// Bold monospace at `size` points. Only valid after [`install`].
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_family_lays_out_text() {
        let ctx = egui::Context::default();
        install(&ctx);
        // Fonts take effect on the next frame.
        // A headless frame: its texture updates are dropped on purpose.
        let frame = |f: &dyn Fn(&mut egui::Ui)| {
            ctx.run_ui(Default::default(), |ui| f(ui))
                .textures_delta
                .clear();
        };
        frame(&|_| {});
        frame(&|ui| {
            let galley =
                ui.painter()
                    .layout_no_wrap("R20.0  M00M".into(), bold(14.0), egui::Color32::WHITE);
            assert!(galley.size().x > 0.0);
        });
    }
}
