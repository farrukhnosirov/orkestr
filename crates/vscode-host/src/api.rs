//! Wire types of the `vscode.*` methods (Orkestr 2.1: moved out of
//! `orkestr-protocol`, so editing them rebuilds only this crate, the `vscode`
//! module crate and `orkestr-app`). The types the event bus carries
//! (`VsCodeStatus`, `VsCodeProgress`, bridge payloads) stay in
//! `orkestr_protocol::methods::vscode` and are re-exported here.

use orkestr_domain::ProjectId;
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::vscode::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Partial update of [`VsCodeConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VsCodeConfigPatch {
    /// See [`VsCodeConfig::auto_stop`].
    #[ts(optional)]
    pub auto_stop: Option<bool>,
    /// See [`VsCodeConfig::idle_stop_secs`].
    #[ts(optional)]
    pub idle_stop_secs: Option<u32>,
    /// See [`VsCodeConfig::auto_restart`].
    #[ts(optional)]
    pub auto_restart: Option<bool>,
    /// See [`VsCodeConfig::pinned_commands`] (replaces the list; ≤ 24 ids).
    #[ts(optional)]
    pub pinned_commands: Option<Vec<String>>,
    /// See [`VsCodeConfig::embed`].
    #[ts(optional)]
    pub embed: Option<bool>,
    /// See [`VsCodeConfig::sync_theme`].
    #[ts(optional)]
    pub sync_theme: Option<bool>,
    /// See [`VsCodeConfig::workspace_trust`].
    #[ts(optional)]
    pub workspace_trust: Option<bool>,
}

/// A downloadable server release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeRelease {
    /// Version (release tag).
    pub version: String,
    /// Asset file name.
    pub asset_name: String,
    /// Download size in bytes.
    pub size_bytes: u64,
    /// Archive URL (GitHub release asset).
    pub download_url: String,
    /// URL of the published `.sha256` file.
    pub sha256_url: String,
    /// Publish time, when known.
    pub published_at: Option<String>,
    /// Release page.
    pub release_page: String,
    /// License of the package (`MIT`).
    pub license: String,
    /// Extension registry the server uses (`https://open-vsx.org`).
    pub extension_registry: String,
    /// Whether this is newer than the installed version.
    pub update_available: bool,
}

/// Params of `vscode.install`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeInstallParams {
    /// Must be `true`: the user accepted that extensions run as their OS user.
    pub accept: bool,
    /// Expected version (from `vscode.checkUpdate`); latest when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub version: Option<String>,
}

/// Params of `vscode.start`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeStartParams {
    /// Project whose root folder is opened; none = empty window.
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
}

/// Result of `vscode.start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeStartResult {
    /// UI URL including the connection token (`http://127.0.0.1:<port>/?tkn=…&folder=…`).
    /// Secret: never log or persist it.
    pub url: String,
    /// Origin (`http://127.0.0.1:<port>`), for window / navigation checks.
    pub origin: String,
    /// Opened folder.
    pub folder: Option<String>,
    /// Status after the start.
    pub status: VsCodeStatus,
}

/// Result of `vscode.logs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeLogsResult {
    /// Recent server output lines (redacted, oldest first).
    pub lines: Vec<String>,
}

/// An extension installed in Orkestr's VS Code extensions directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExtension {
    /// Extension id `publisher.name` (lowercase).
    pub id: String,
    /// Installed version.
    pub version: Option<String>,
    /// Disabled from Orkestr (`VsCodeConfig::disabled_extensions`).
    #[serde(default)]
    pub disabled: bool,
    /// The enabled/disabled state changes on the next VS Code (re)start.
    #[serde(default)]
    pub restart_required: bool,
}

/// Result of `vscode.listExtensions` / `vscode.installExtension`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExtensionsResult {
    /// Installed extensions, sorted by id.
    pub extensions: Vec<VsCodeExtension>,
}

/// Params of `vscode.installExtension`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeInstallExtensionParams {
    /// Open VSX id `publisher.name`, optionally `@version`
    /// (e.g. `anthropic.claude-code`).
    pub id: String,
}

/// Params of `vscode.uninstall`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeUninstallParams {
    /// Also delete VS Code user settings and installed extensions.
    #[serde(default)]
    #[ts(optional)]
    pub purge: Option<bool>,
}

/// A command of a VS Code extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeCommandInfo {
    /// Command id (`rainbow-csv.Align`).
    pub id: String,
    /// Title (localized from the extension's `package.nls*.json` when available).
    pub title: String,
    /// Category shown before the title in VS Code's palette.
    pub category: Option<String>,
    /// Hidden from VS Code's command palette (`when: false`) or registered
    /// only at runtime — the extension's "hidden" functions.
    pub hidden: bool,
    /// Not declared in the manifest; found through the bridge at runtime.
    pub runtime_only: bool,
    /// Looks destructive: `vscode.execute` requires `confirmed: true`.
    pub dangerous: bool,
    /// Default keybinding declared by the extension.
    pub keybinding: Option<String>,
}

/// A view container (activity bar / panel) of an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeViewContainer {
    /// Container id.
    pub id: String,
    /// Title.
    pub title: String,
    /// `activitybar`, `panel`, …
    pub location: String,
    /// Command that focuses it (`workbench.view.extension.<id>`).
    pub command: String,
}

/// An installed extension with its commands (from its manifest on disk).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExtensionCommands {
    /// `publisher.name` (lowercase).
    pub id: String,
    /// Display name.
    pub display_name: String,
    /// Description.
    pub description: Option<String>,
    /// Installed version.
    pub version: Option<String>,
    /// Publisher.
    pub publisher: String,
    /// Icon as a `data:` URL (≤ 256 KiB raster images only).
    pub icon: Option<String>,
    /// Marketplace categories.
    pub categories: Vec<String>,
    /// Commands (declared ones first, then runtime-only ones).
    pub commands: Vec<VsCodeCommandInfo>,
    /// View containers (open with `vscode.openView`).
    pub view_containers: Vec<VsCodeViewContainer>,
    /// The extension contributes settings.
    pub has_settings: bool,
    /// Install directory.
    pub dir: String,
}

/// Params of `vscode.commands`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VsCodeCommandsParams {
    /// Only this extension.
    #[ts(optional)]
    pub extension_id: Option<String>,
    /// UI locale for titles (`ru`, `en`).
    #[ts(optional)]
    pub locale: Option<String>,
}

/// Result of `vscode.commands`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeCommandsResult {
    /// Installed extensions with their commands (the Orkestr bridge is left out).
    pub extensions: Vec<VsCodeExtensionCommands>,
    /// A VS Code window is connected (commands can run right away).
    pub bridge_connected: bool,
    /// Whether the connected window trusts its folder (`null` = no window).
    /// In Restricted Mode VS Code disables most extensions, so their commands
    /// are not found until the folder is trusted (`workbench.trust.manage`).
    pub workspace_trusted: Option<bool>,
}

/// Params of `vscode.execute`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExecuteParams {
    /// Command id.
    pub command_id: String,
    /// Arguments (JSON; `{"$uri": "/abs/path"}` becomes a `vscode.Uri`).
    #[serde(default)]
    #[ts(optional, type = "Array<unknown>")]
    pub args: Option<Vec<serde_json::Value>>,
    /// The user confirmed a dangerous command.
    #[serde(default)]
    #[ts(optional)]
    pub confirmed: Option<bool>,
    /// Wait this long (ms, ≤ 120000) for a VS Code window to connect.
    #[serde(default)]
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

/// Result of `vscode.execute` / `vscode.openView` / `vscode.openFile` / `vscode.runTask`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExecuteResult {
    /// What the command returned (JSON, truncated at 64 KiB).
    #[ts(type = "unknown")]
    pub result: serde_json::Value,
    /// Duration in ms.
    pub duration_ms: u64,
}

/// Params of `vscode.openView`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeOpenViewParams {
    /// Extension whose view container to focus.
    pub extension_id: String,
    /// Container id; the extension's first one when omitted.
    #[serde(default)]
    #[ts(optional)]
    pub container_id: Option<String>,
    /// Open the extension's settings instead of its view.
    #[serde(default)]
    #[ts(optional)]
    pub settings: Option<bool>,
    /// See [`VsCodeExecuteParams::wait_ms`].
    #[serde(default)]
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

/// Params of `vscode.openFile`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeOpenFileParams {
    /// Absolute path.
    pub path: String,
    /// 1-based line.
    #[serde(default)]
    #[ts(optional)]
    pub line: Option<u32>,
    /// 1-based column.
    #[serde(default)]
    #[ts(optional)]
    pub column: Option<u32>,
    /// See [`VsCodeExecuteParams::wait_ms`].
    #[serde(default)]
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

/// A VS Code task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeTaskInfo {
    /// Task name.
    pub name: String,
    /// Source (`npm`, `Workspace`, …).
    pub source: String,
    /// Detail line.
    #[serde(default)]
    pub detail: Option<String>,
}

/// Result of `vscode.tasks`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeTasksResult {
    /// Tasks of the open workspace.
    pub tasks: Vec<VsCodeTaskInfo>,
}

/// Params of `vscode.runTask`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeRunTaskParams {
    /// Task name.
    pub name: String,
    /// Task source, to disambiguate.
    #[serde(default)]
    #[ts(optional)]
    pub source: Option<String>,
    /// Running a task executes a shell command: the user must confirm.
    #[serde(default)]
    #[ts(optional)]
    pub confirmed: Option<bool>,
    /// See [`VsCodeExecuteParams::wait_ms`].
    #[serde(default)]
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

/// Params of `vscode.tasks`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VsCodeTasksParams {
    /// See [`VsCodeExecuteParams::wait_ms`].
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

/// Params of `vscode.uninstallExtension`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeExtensionIdParams {
    /// Extension id `publisher.name`.
    pub id: String,
}

/// Params of `vscode.installVsix`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeInstallVsixParams {
    /// Absolute path of a local `.vsix` file.
    pub path: String,
}

/// Params of `vscode.setExtensionEnabled`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeSetExtensionEnabledParams {
    /// Extension id `publisher.name`.
    pub id: String,
    /// Desired state.
    pub enabled: bool,
}

/// Color kind of an Orkestr theme pushed to VS Code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VsCodeThemeKind {
    /// Dark theme (base `Default Dark Modern`).
    #[default]
    Dark,
    /// Light theme (base `Default Light Modern`).
    Light,
}

/// Params of `vscode.syncTheme`: the Orkestr theme as VS Code workbench colors.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeSyncThemeParams {
    /// Dark or light base theme.
    pub kind: VsCodeThemeKind,
    /// Workbench color id → `#rrggbb` / `#rrggbbaa` (≤ 400 entries).
    pub colors: std::collections::BTreeMap<String, String>,
    /// See [`VsCodeExecuteParams::wait_ms`].
    #[serde(default)]
    #[ts(optional)]
    pub wait_ms: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_flags_default_off() {
        let e: VsCodeExtension = serde_json::from_str(r#"{"id":"a.b","version":"1.0.0"}"#).unwrap();
        assert!(!e.disabled && !e.restart_required);
    }

    #[test]
    fn install_requires_explicit_field() {
        assert!(serde_json::from_str::<VsCodeInstallParams>("{}").is_err(), "accept must be sent explicitly");
        let p: VsCodeInstallParams = serde_json::from_str(r#"{"accept":true}"#).unwrap();
        assert!(p.accept);
    }
}
