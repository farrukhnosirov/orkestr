//! `plugins.*` — Plugin SDK host: signed `.orkp` packages, WASM sandbox,
//! permission grants, per-plugin disable, global kill switch and safe mode
//! (Phase 7, ADR-0034). **Owner: WP1** (handlers in `crates/modules/plugins/src/rpc/plugins.rs`).
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_plugins::api`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{Capability, PermissionRequest, Plugin, PluginId, PluginManifest, PluginState, Timestamp};

/// A permission the user granted (or denied) to a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginGrant {
    /// Capability.
    pub capability: Capability,
    /// Scope (host, secret ref, method); `None` = the whole capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scope: Option<String>,
    /// Granted (`true`) or denied (`false`).
    pub allowed: bool,
    /// Decision time.
    pub decided_at: Timestamp,
}

/// An installed plugin with its manifest, grants and runtime status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginInfo {
    /// The installed plugin.
    pub plugin: Plugin,
    /// Manifest.
    pub manifest: PluginManifest,
    /// Decided permissions.
    pub grants: Vec<PluginGrant>,
    /// Requested permissions not decided yet (the install prompt shows these).
    pub pending_grants: Vec<PermissionRequest>,
    /// Publisher key fingerprint the package was signed with (`None` = unsigned dev package).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_fingerprint: Option<String>,
    /// Package sha256 (hex).
    pub sha256: String,
    /// Last error (trap, timeout, quarantine reason).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_error: Option<String>,
}

// --- events ------------------------------------------------------------------------------

/// `PluginInstalled`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginInstalledPayload {
    /// The plugin.
    pub plugin: PluginInfo,
}

/// `PluginStateChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginStateChangedPayload {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Package id.
    pub package_id: String,
    /// New state.
    pub state: PluginState,
    /// Why (user, kill switch, emergency stop, quarantine reason, uninstalled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// `PluginCallDenied`: a host call was refused (capability not granted, scope mismatch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginCallDeniedPayload {
    /// Plugin.
    pub plugin_id: PluginId,
    /// Package id.
    pub package_id: String,
    /// Host op (`HttpFetch`, `SecretGet`, `RpcRead`, ...).
    pub op: String,
    /// Target (host, secret ref, method), redacted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target: Option<String>,
    /// Reason.
    pub reason: String,
}
