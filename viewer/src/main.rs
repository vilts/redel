//! Viewer entry points: native window, or a canvas in the browser (Trunk).

mod app;
mod document;

/// Native: `redel [file]` opens the file at start.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    env_logger::init();
    let initial = std::env::args_os().nth(1).map(|path| {
        let path = std::path::PathBuf::from(path);
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        (name, std::fs::read(&path).map_err(|e| e.to_string()))
    });

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("redel")
            .with_inner_size([1100.0, 750.0]),
        ..Default::default()
    };
    eframe::run_native(
        "redel",
        options,
        Box::new(move |cc| {
            let mut app = app::ViewerApp::new(cc);
            if let Some((name, bytes)) = initial {
                app.open_initial(name, bytes);
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    eframe::WebLogger::init(log::LevelFilter::Debug).ok();
    let options = eframe::WebOptions::default();

    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("redel_canvas"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("canvas #redel_canvas missing from index.html");

        eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(|cc| Ok(Box::new(app::ViewerApp::new(cc)))),
            )
            .await
            .expect("failed to start the viewer");
    });
}
