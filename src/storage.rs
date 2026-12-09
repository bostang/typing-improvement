//! Browser storage and files.
//!
//! Your data lives on the server. The browser only keeps the colour theme and
//! the text on screen, plus (until you move it) whatever the earlier
//! browser-only version stored here.

use serde::{de::DeserializeOwned, Serialize};
use typing_core::api::{Backup, BACKUP_APP};
use wasm_bindgen::JsCast;

// Written by the browser-only version.
pub const KEY_SETTINGS: &str = "typing-coach.settings";
pub const KEY_PROFILE: &str = "typing-coach.profile";
pub const KEY_LIBRARY: &str = "typing-coach.library";
pub const KEY_LEDGER: &str = "typing-coach.usage";
pub const KEY_CURRENT: &str = "typing-coach.current";
pub const KEY_API: &str = "typing-coach.api-key";
pub const KEY_THEME: &str = "typing-coach.theme";

const LEGACY_KEYS: [&str; 4] = [KEY_SETTINGS, KEY_PROFILE, KEY_LIBRARY, KEY_LEDGER];

/// What the browser-only version kept here, as a backup the server can import.
/// `None` when there is nothing worth keeping (bare settings are dropped).
pub fn legacy_backup() -> Option<Backup> {
    if LEGACY_KEYS.iter().all(|k| load_raw(k).is_none()) {
        return None;
    }
    let b = Backup {
        app: BACKUP_APP.into(),
        version: 1,
        exported_ts: js_sys::Date::now(),
        settings: load(KEY_SETTINGS),
        profile: load(KEY_PROFILE),
        library: load(KEY_LIBRARY),
        ledger: load(KEY_LEDGER),
    };
    let worth_keeping = b.profile.as_ref().is_some_and(|p| !p.history.is_empty())
        || b.library
            .as_ref()
            .is_some_and(|l| !l.passages.is_empty() || !l.words.is_empty())
        || b.ledger.as_ref().is_some_and(|l| l.requests > 0);
    if worth_keeping {
        Some(b)
    } else {
        clear_legacy();
        None
    }
}

pub fn clear_legacy() {
    for k in LEGACY_KEYS {
        remove(k);
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    let raw = storage()?.get_item(key).ok().flatten()?;
    serde_json::from_str(&raw).ok()
}

pub fn save<T: Serialize>(key: &str, value: &T) {
    if let (Some(s), Ok(json)) = (storage(), serde_json::to_string(value)) {
        let _ = s.set_item(key, &json);
    }
}

pub fn load_raw(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

pub fn save_raw(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

pub fn remove(key: &str) {
    if let Some(s) = storage() {
        let _ = s.remove_item(key);
    }
}

/// Offer `contents` to the user as a downloaded file.
pub fn download(filename: &str, contents: &str, mime: &str) -> Result<(), String> {
    let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(contents));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts)
        .map_err(|_| "could not create file".to_string())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "could not create download link".to_string())?;
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(|_| "could not create link")?
        .unchecked_into();
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// Read the first file selected in an `<input type="file">`.
pub async fn read_selected_file(input: &web_sys::HtmlInputElement) -> Result<String, String> {
    let file = input
        .files()
        .and_then(|f| f.get(0))
        .ok_or("no file selected")?;
    let text = wasm_bindgen_futures::JsFuture::from(file.text())
        .await
        .map_err(|_| "could not read the file".to_string())?;
    text.as_string()
        .ok_or_else(|| "the file is not text".to_string())
}
