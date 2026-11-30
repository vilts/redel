//! Viewer entry points: native window, or a canvas in the browser (Trunk).

mod alarms_view;
mod app;
mod checks_view;
mod compare_view;
mod document;
mod export;
mod fonts;
mod io_view;
mod ladder_view;
mod listing_view;
mod minimap;
mod params_view;
mod pdf;
mod save;
mod search;
mod symbols_view;
mod theme;
mod trace;
mod xref_view;

/// Native: `redel [rom] [parameter file] [--net N] [--compare other-rom]`
/// opens the files at start (the ROM, and a PMC parameter backup),
/// optionally at net N, and compares the ROM with another one.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    env_logger::init();
    let mut paths = Vec::new();
    let mut net = None;
    let mut compare = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--net" {
            net = args.next().and_then(|n| n.to_str()?.parse::<u32>().ok());
        } else if arg == "--compare" {
            compare = args.next().map(std::path::PathBuf::from);
        } else {
            paths.push(std::path::PathBuf::from(arg));
        }
    }
    let read = |path: std::path::PathBuf| {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        (name, std::fs::read(&path).map_err(|e| e.to_string()))
    };
    let initial: Vec<_> = paths.into_iter().map(read).collect();
    let compare = compare.map(read);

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
            app.open_initial(initial, net);
            if let Some((name, bytes)) = compare {
                app.open_compare_initial(name, bytes);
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
