//! `app_restart`: restarts the desktop app (Settings → Modules, "Restart
//! required" after a module change that cannot be applied live).
//!
//! It goes through the normal exit path: `request_restart` asks the event
//! loop to exit, so `RunEvent::Exit` runs as on a regular quit — the embedded
//! core shuts down cleanly (`lib.rs`), the single-instance mutex is released
//! (otherwise the new process would hand over to the dying one and exit) —
//! and only then Tauri starts the executable again. `AppHandle::restart` is
//! not used: called on the main thread (where sync commands run) it restarts
//! the process right away, skipping `RunEvent::Exit` and the core shutdown.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};

use crate::ShellState;

/// Restarts the app; the embedded core is stopped first, as on quit.
#[tauri::command]
pub async fn app_restart(app: AppHandle) {
    tracing::info!("app restart requested");
    // Window close events during the exit must not be taken for "hide to tray".
    app.state::<ShellState>().quitting.store(true, Ordering::Release);
    app.request_restart();
}
