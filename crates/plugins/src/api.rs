//! Wire types of `plugins.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::plugins` and are
//! re-exported here).

use orkestr_domain::{Capability, PermissionRequest, PluginId, PluginKind, Timestamp};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::plugins::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `plugins.list` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListPluginsParams {
    /// Only plugins contributing this kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<PluginKind>,
}

/// `plugins.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListPluginsResult {
    /// Installed plugins.
    pub plugins: Vec<PluginInfo>,
    /// Safe mode: no plugin code is loaded (persisted across restarts).
    pub safe_mode: bool,
}

/// Params naming one plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginIdParams {
    /// Plugin.
    pub plugin_id: PluginId,
}

/// Result carrying one plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginResult {
    /// The plugin.
    pub plugin: PluginInfo,
}

/// `plugins.install` params: a local `.orkp` file **or** the package bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstallPluginParams {
    /// Path of a `.orkp` file on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// Package bytes (base64).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub package_base64: Option<String>,
    /// Install source label (`marketplace:<sourceId>/<entryId>`, `file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<String>,
}

/// `plugins.install` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstallPluginResult {
    /// The installed plugin (state `Installed` until grants are decided).
    pub plugin: PluginInfo,
    /// Permissions the user must decide (`plugins.grant`).
    pub pending_grants: Vec<PermissionRequest>,
}

/// One permission decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GrantDecision {
    /// Capability.
    pub capability: Capability,
    /// Scope (must match the request).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scope: Option<String>,
    /// Allow or deny.
    pub allow: bool,
}

/// `plugins.grant` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GrantPluginParams {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Decisions.
    pub decisions: Vec<GrantDecision>,
    /// Enable the plugin once every request is decided.
    #[serde(default)]
    pub enable: bool,
}

/// `plugins.enable` / `plugins.disable` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginStateParams {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Reason (audited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// `plugins.killAll` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KillAllPluginsParams {
    /// Reason (audited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// `plugins.killAll` result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KillAllPluginsResult {
    /// Plugins moved to `Killed`.
    pub killed: u32,
    /// In-flight calls interrupted.
    pub calls_interrupted: u32,
}

/// `plugins.setSafeMode` params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetSafeModeParams {
    /// Safe mode on/off.
    pub enabled: bool,
}

/// `plugins.setSafeMode` result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SafeModeResult {
    /// Current safe mode.
    pub safe_mode: bool,
}

/// `plugins.invoke` params: call one tool of a code plugin directly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvokePluginParams {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Tool name (from the manifest).
    pub tool: String,
    /// JSON input.
    #[ts(type = "unknown")]
    pub input: serde_json::Value,
    /// Project context (for RPC reads / audit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<orkestr_domain::ProjectId>,
}

/// `plugins.invoke` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvokePluginResult {
    /// JSON output.
    #[ts(type = "unknown")]
    pub output: serde_json::Value,
    /// Fuel consumed.
    pub fuel_used: u64,
    /// Wall-clock duration.
    pub duration_ms: u64,
}

/// `plugins.logs` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginLogsParams {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Max lines (newest last; default 200).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// One plugin log line (plugin `Log` host calls, host decisions, traps).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginLogLine {
    /// Time.
    pub ts: Timestamp,
    /// `trace|debug|info|warn|error`.
    pub level: String,
    /// Message (redacted).
    pub message: String,
}

/// `plugins.logs` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginLogsResult {
    /// Lines.
    pub lines: Vec<PluginLogLine>,
}
