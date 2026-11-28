use eframe::egui;

/// Top-level viewer state.
#[derive(Default)]
pub struct ViewerApp {}

impl ViewerApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::default()
    }
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("redel");
            ui.label("Ladder program viewer. Supports FANUC PMC ROMs (work in progress).");
            ui.label("Files are read locally and never leave this machine.");
        });
    }
}
