//! Browser-local recovery for the active drawing in the standalone web app.
//!
//! A compact DXF snapshot is kept in localStorage while the active drawing has unsaved changes.
//! The embedded/hosted mode uses its host bridge instead and does not write a second copy here.

use std::sync::Arc;

use cadcraft_engine::{DocState, Session};
use wasm_bindgen::prelude::wasm_bindgen;

/// Keep the base64 representation below typical per-origin localStorage quotas.
const MAX_RECOVERY_BYTES: usize = 3 * 1024 * 1024;

#[wasm_bindgen(inline_js = r#"
const RECOVERY_KEY = "cadcraft.web.recovery.v1";
const MAX_RECOVERY_BYTES = 3 * 1024 * 1024;

function readRecovery() {
  try {
    const raw = localStorage.getItem(RECOVERY_KEY);
    if (!raw) return null;
    const value = JSON.parse(raw);
    if (value.version !== 1 || typeof value.title !== "string" || typeof value.data !== "string") return null;
    return value;
  } catch (_) {
    return null;
  }
}

export function saveBrowserRecovery(title, bytes) {
  try {
    if (bytes.length === 0 || bytes.length > MAX_RECOVERY_BYTES) return false;
    let binary = "";
    for (let offset = 0; offset < bytes.length; offset += 0x8000) {
      binary += String.fromCharCode(...bytes.subarray(offset, Math.min(offset + 0x8000, bytes.length)));
    }
    localStorage.setItem(RECOVERY_KEY, JSON.stringify({ version: 1, title, data: btoa(binary) }));
    return true;
  } catch (_) {
    return false;
  }
}

export function browserRecoveryTitle() {
  const value = readRecovery();
  return value ? value.title : "";
}

export function browserRecoveryBytes() {
  try {
    const value = readRecovery();
    if (!value) return new Uint8Array();
    const binary = atob(value.data);
    if (binary.length === 0 || binary.length > MAX_RECOVERY_BYTES) return new Uint8Array();
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
  } catch (_) {
    return new Uint8Array();
  }
}

export function clearBrowserRecovery() {
  try { localStorage.removeItem(RECOVERY_KEY); } catch (_) { /* storage may be disabled */ }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = saveBrowserRecovery)]
    fn save_browser_recovery(title: &str, bytes: &[u8]) -> bool;
    #[wasm_bindgen(js_name = browserRecoveryTitle)]
    fn browser_recovery_title() -> String;
    #[wasm_bindgen(js_name = browserRecoveryBytes)]
    fn browser_recovery_bytes() -> js_sys::Uint8Array;
    #[wasm_bindgen(js_name = clearBrowserRecovery)]
    fn clear_browser_recovery();
}

/// Restore the last standalone-web recovery snapshot, if it is valid DXF.
pub fn restore_session() -> Option<Session> {
    let title = browser_recovery_title();
    if title.trim().is_empty() {
        return None;
    }
    let bytes = browser_recovery_bytes().to_vec();
    if bytes.is_empty() || bytes.len() > MAX_RECOVERY_BYTES {
        return None;
    }
    match cadcraft_io::read(&bytes, "cadcraft-recovery.dxf") {
        Ok(drawing) => {
            let mut session = Session::empty();
            let mut state = DocState::new(drawing, &title, None);
            // Keep the restored drawing dirty so the browser title and normal Save action make
            // clear that this recovered copy has not yet been written to the user's chosen file.
            state.saved = Arc::new(state.doc.as_ref().clone());
            session.docs.push(state);
            Some(session)
        }
        Err(error) => {
            log::warn!("browser recovery snapshot could not be opened: {error}");
            clear_browser_recovery();
            None
        }
    }
}

/// Refresh the active drawing's recovery snapshot, or remove it after a successful save/close.
pub fn persist(session: &Session) {
    let Ok(state) = session.state() else {
        clear_browser_recovery();
        return;
    };
    if !state.is_dirty() {
        clear_browser_recovery();
        return;
    }
    let recovery = match state.recovery_drawing() {
        Ok(drawing) => drawing,
        Err(error) => {
            log::warn!("browser recovery snapshot was not updated: {error}");
            return;
        }
    };
    match cadcraft_io::write(&recovery, "cadcraft-recovery.dxf") {
        Ok(bytes) if save_browser_recovery(&state.title, &bytes) => {}
        Ok(bytes) => log::warn!("browser recovery snapshot was not stored ({} bytes; storage quota or 3 MiB limit)", bytes.len()),
        Err(error) => log::warn!("browser recovery snapshot could not be serialized: {error}"),
    }
}
