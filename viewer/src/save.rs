//! Saving an exported file: a save dialog on the desktop, a download in
//! the browser. Nothing is uploaded anywhere.

use std::sync::{Arc, Mutex};

/// Outcome message for the status bar.
pub type Notice = Arc<Mutex<Option<String>>>;

fn notify(notice: &Notice, text: String) {
    if let Ok(mut n) = notice.lock() {
        *n = Some(text);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(name: String, bytes: Vec<u8>, notice: Notice, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        pollster::block_on(async move {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_title("Save export")
                .set_file_name(&name)
                .save_file()
                .await
            else {
                return;
            };
            let path = handle.path().to_path_buf();
            let msg = match std::fs::write(&path, &bytes) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Could not save {}: {e}", path.display()),
            };
            notify(&notice, msg);
            ctx.request_repaint();
        });
    });
}

#[cfg(target_arch = "wasm32")]
pub fn save(name: String, bytes: Vec<u8>, notice: Notice, ctx: eframe::egui::Context) {
    let msg = match download(&name, &bytes) {
        Ok(()) => format!("Downloaded {name}"),
        Err(e) => format!("Could not download {name}: {e}"),
    };
    notify(&notice, msg);
    ctx.request_repaint();
}

/// Offer `bytes` as a file download through a temporary object URL.
#[cfg(target_arch = "wasm32")]
fn download(name: &str, bytes: &[u8]) -> Result<(), String> {
    use eframe::wasm_bindgen::JsCast as _;

    let err = |e: eframe::wasm_bindgen::JsValue| format!("{e:?}");
    let array = js_sys::Array::new();
    array.push(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&array).map_err(err)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(err)?;
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(err)?
        .dyn_into()
        .map_err(|_| "not an anchor element".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    web_sys::Url::revoke_object_url(&url).map_err(err)?;
    Ok(())
}
