//! Real-time events pushed from Rust to the UI.

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

pub const DOWNLOADS_UPDATED: &str = "keepsy://downloads";
pub const LIBRARY_SCAN: &str = "keepsy://library-scan";
pub const LIBRARY_CHANGED: &str = "keepsy://library-changed";
pub const NOTIFY: &str = "keepsy://notify";
pub const INTEGRATION_STATUS: &str = "keepsy://integration-status";

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    /// "success" | "info" | "warning" | "error"
    pub kind: String,
    pub title: String,
    pub message: String,
}

pub fn emit<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: S) {
    if let Err(e) = app.emit(event, payload) {
        tracing::warn!(event, error = %e, "emit failed");
    }
}

pub fn notify(app: &AppHandle, kind: &str, title: impl Into<String>, message: impl Into<String>) {
    emit(
        app,
        NOTIFY,
        Notice { kind: kind.into(), title: title.into(), message: message.into() },
    );
}

/// Native Windows toast (used for completed downloads when the window may be hidden).
pub fn system_notification(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::debug!(error = %e, "system notification failed");
    }
}
