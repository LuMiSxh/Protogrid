// SPDX-License-Identifier: MPL-2.0
//! The browser build: the wasm entrypoint, the tab's autosave, and the downloads the editor needs.

use protogrid_core::{Document, Session, SheetId};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::app::application;
use crate::persist;

/// The key the tab's autosave lives under in `localStorage`.
const AUTOSAVE: &str = "protogrid.autosave";

/// The wasm entrypoint: the same application the desktop binary runs.
#[wasm_bindgen(start)]
pub fn start() {
	application().run();
}

/// The blueprint the tab last autosaved, or `session` when there is none or it does not open.
pub fn restore(session: Session, sheet: SheetId) -> (Session, SheetId) {
	let Some(json) = load_key(AUTOSAVE) else {
		return (session, sheet);
	};
	let Ok(document) = Document::from_json(&json) else {
		eprintln!("protogrid: the tab's autosave does not read back; starting blank");
		return (session, sheet);
	};
	persist::open(document, session.shared_catalog()).unwrap_or((session, sheet))
}

/// Writes `document` to the tab's autosave, replacing the last one.
pub fn save(document: &Document) {
	let json = match document.to_json() {
		Ok(json) => json,
		Err(error) => {
			eprintln!("protogrid: the tab's autosave was not written: {error}");
			return;
		}
	};
	if !store_key(AUTOSAVE, &json) {
		eprintln!("protogrid: the browser refused the tab's autosave (storage full or disabled)");
	}
}

/// Hands `bytes` to the browser as a file download.
pub fn download(name: &str, mime: &str, bytes: &[u8]) {
	download_file(name, mime, bytes);
}

#[wasm_bindgen(inline_js = r#"
export function protogrid_download(name, mime, bytes) {
    const blob = new Blob([bytes], { type: mime });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function protogrid_load(key) {
    try {
        return window.localStorage.getItem(key);
    } catch (error) {
        return null;
    }
}

export function protogrid_store(key, value) {
    try {
        window.localStorage.setItem(key, value);
        return true;
    } catch (error) {
        return false;
    }
}
"#)]
extern "C" {
	#[wasm_bindgen(js_name = protogrid_download)]
	fn download_file(name: &str, mime: &str, bytes: &[u8]);

	#[wasm_bindgen(js_name = protogrid_load)]
	fn load_key(key: &str) -> Option<String>;

	#[wasm_bindgen(js_name = protogrid_store)]
	fn store_key(key: &str, value: &str) -> bool;
}
