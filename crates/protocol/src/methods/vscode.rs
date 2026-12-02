//! `vscode.*` — the embedded VS Code panel (VSCodium REH web server).
//!
//! Orkestr can download the open-source VSCodium "remote extension host —
//! web" server (MIT, extensions from Open VSX — never the Microsoft
//! Marketplace) on demand, verify its published sha256, and run it on
//! `127.0.0.1` with a random connection token. The desktop shows its UI in a
//! dedicated window; extensions run inside that server **as the user**
//! (untrusted code) — the install call therefore requires explicit consent.
//!
//! * `vscode.status` — install / run state (never contains the token).
//! * `vscode.checkUpdate` — the latest release for this OS/arch (size, URLs).
//! * `vscode.install {accept: true}` — download + sha256 verify + extract
//!   (background; progress via `VsCodeProgress` events).
//! * `vscode.cancelInstall`, `vscode.uninstall`.
//! * `vscode.start {projectId}` — start (or reuse) the server and return the
//!   UI URL **with** the connection token for that project's folder.
//! * `vscode.stop`, `vscode.keepAlive` (idle auto-stop), `vscode.setConfig`,
//!   `vscode.logs` (redacted server output).
//! * `vscode.listExtensions` / `vscode.installExtension {id}` — extensions
//!   in Orkestr's own VS Code extensions directory (Open VSX, via the
//!   installed server's CLI).
//! * `vscode.commands` / `vscode.execute` / `vscode.openView` /
//!   `vscode.openFile` / `vscode.tasks` / `vscode.runTask` — run extension
//!   commands through the Orkestr bridge extension (auto-installed, loopback,
//!   one-time token; every execution audited, dangerous ones confirmed).
//!
//! Only the types the event bus carries live here; the method params /
//! results are in `orkestr_vscode_host::api` (Orkestr 2.1).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::Timestamp;

/// Lifecycle state of the VS Code server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VsCodeState {
    /// The server is not downloaded yet.
    NotInstalled,
    /// Downloading / verifying / extracting the server package.
    Installing,
    /// Installed and not running.
    Stopped,
    /// The server process is starting (waiting for its port).
    Starting,
    /// Running and healthy.
    Running,
    /// Crashed; waiting for the restart back-off.
    Restarting,
    /// Stopping.
    Stopping,
    /// Failed (install or start); see `error` and `vscode.logs`.
    Error,
}

/// Phase of an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VsCodeInstallPhase {
    /// Resolving the release.
    Resolving,
    /// Downloading the archive.
    Downloading,
    /// Checking the sha256.
    Verifying,
    /// Unpacking.
    Extracting,
}

/// Install progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeProgress {
    /// Phase.
    pub phase: VsCodeInstallPhase,
    /// Bytes downloaded (or files extracted while extracting).
    pub done: u64,
    /// Total bytes (or files), when known.
    pub total: Option<u64>,
    /// Version being installed.
    pub version: Option<String>,
}

/// An installed server package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeInstallation {
    /// VSCodium version, e.g. `1.135.06055`.
    pub version: String,
    /// Asset file name it was installed from.
    pub asset_name: String,
    /// Verified sha256 (hex) of the archive.
    pub sha256: String,
    /// Archive size in bytes.
    pub size_bytes: u64,
    /// Install time.
    pub installed_at: Timestamp,
    /// Install directory.
    pub dir: String,
}

/// A running server (no token: see `vscode.start`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeRunning {
    /// Loopback port.
    pub port: u16,
    /// Server process id.
    pub pid: Option<u32>,
    /// Start time of the current process.
    pub started_at: Timestamp,
    /// Automatic restarts after crashes since the user started it.
    pub restarts: u32,
}

/// User configuration of the VS Code server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VsCodeConfig {
    /// Stop the server when no VS Code panel/window has been open for
    /// `idleStopSecs` (default on: extensions run only while VS Code is used).
    pub auto_stop: bool,
    /// Grace period of the auto-stop, seconds (30..=3600).
    pub idle_stop_secs: u32,
    /// Restart the server automatically after a crash (with back-off).
    pub auto_restart: bool,
    /// Extension commands pinned to the left rail / Mission Control quick actions.
    pub pinned_commands: Vec<String>,
    /// Show the VS Code workbench inside the Orkestr window (VS Code panel,
    /// ADR-0043); `false` = the separate VS Code window (ADR-0025 launcher).
    pub embed: bool,
    /// Keep VS Code's colors in sync with the Orkestr theme (bridge extension).
    pub sync_theme: bool,
    /// Extensions disabled from Orkestr (moved out of the extensions directory
    /// while the server is stopped; applied on the next start).
    pub disabled_extensions: Vec<String>,
    /// VS Code's Workspace Trust (Restricted Mode until a folder is trusted).
    /// Off by default (ADR-0043): Orkestr only opens folders the user
    /// registered as projects, and Restricted Mode disables most extensions.
    /// Applied on the next server start.
    pub workspace_trust: bool,
}

impl Default for VsCodeConfig {
    fn default() -> Self {
        Self {
            auto_stop: true,
            idle_stop_secs: 120,
            auto_restart: true,
            pinned_commands: Vec::new(),
            embed: true,
            sync_theme: true,
            disabled_extensions: Vec::new(),
            workspace_trust: false,
        }
    }
}

/// Status of the VS Code integration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeStatus {
    /// Lifecycle state.
    pub state: VsCodeState,
    /// Release target of this host (`win32-x64`, `darwin-arm64`, …); `null`
    /// when no server build exists for this OS/architecture.
    pub target: Option<String>,
    /// Why this host is unsupported (when `target` is null).
    pub unsupported_reason: Option<String>,
    /// Installed package.
    pub installed: Option<VsCodeInstallation>,
    /// Running process.
    pub running: Option<VsCodeRunning>,
    /// Install progress (while `installing`).
    pub progress: Option<VsCodeProgress>,
    /// Last error (redacted).
    pub error: Option<String>,
    /// Root of the server data (`<data_dir>/vscode-server`).
    pub data_dir: String,
    /// Configuration.
    pub config: VsCodeConfig,
    /// A VS Code window is connected through the Orkestr bridge extension
    /// (extension commands can run).
    /// Defaults to `false` so events stored before the bridge existed still replay.
    #[serde(default)]
    pub bridge_connected: bool,
}

/// `VsCodeCommandExecuted` payload: an extension command ran through the bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeCommandExecutedPayload {
    /// Command id (or `openFile` / `runTask:<name>`).
    pub command_id: String,
    /// Whether it succeeded.
    pub ok: bool,
    /// Error message (redacted).
    pub error: Option<String>,
    /// Duration in ms.
    pub duration_ms: u64,
}

/// `VsCodeBridgeSignal` payload: the embedded VS Code asked Orkestr for
/// something (a keybinding of the bridge extension).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeBridgeSignalPayload {
    /// `focusOrkestr` (return keyboard focus to Orkestr) or `showPalette`
    /// (open Orkestr's command palette).
    pub signal: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_config_fields_default_on_for_old_files() {
        let c: VsCodeConfig = serde_json::from_str(r#"{"autoStop":false}"#).unwrap();
        assert!(c.embed, "the workbench opens inside Orkestr by default");
        assert!(c.sync_theme);
        assert!(c.disabled_extensions.is_empty());
        assert!(!c.workspace_trust, "Orkestr projects open without Restricted Mode");
    }

    #[test]
    fn config_defaults_are_safe() {
        let c: VsCodeConfig = serde_json::from_str("{}").unwrap();
        assert!(c.auto_stop, "extensions run only while VS Code is used by default");
        assert!(c.auto_restart);
        assert_eq!(c.idle_stop_secs, 120);
    }

    #[test]
    fn status_without_bridge_field_still_parses() {
        let json = r#"{"state":"notInstalled","target":null,"unsupportedReason":null,"installed":null,
            "running":null,"progress":null,"error":null,"dataDir":"x","config":{}}"#;
        let s: VsCodeStatus = serde_json::from_str(json).unwrap();
        assert!(!s.bridge_connected, "events stored before the bridge must still replay");
    }
}
