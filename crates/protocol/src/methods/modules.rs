//! `modules.*` — switchable parts of the product (Orkestr 2.0).
//!
//! A **module** is a part of Orkestr that can be turned off: its RPC areas,
//! services and background tasks in the core plus its UI (panels, commands,
//! settings sections, voice commands). The **core** is always on.
//!
//! * Built-in modules ([`ModuleKind::Builtin`]) live in the core process; their
//!   catalogue is the constant [`CATALOG`] — the single source of truth for the
//!   core (gating, start/stop), remote authorization and tests.
//! * External modules ([`ModuleKind::External`]) are third-party packages with
//!   their own process and an iframe UI (stage 4).
//!
//! Calling any method of a disabled module fails with
//! [`crate::RpcErrorCode::ModuleDisabled`] (`module_disabled`, data
//! `{ "module": "<id>" }`). `modules.*` and the core areas always work.
//!
//! Persistence (core): `<config_dir>/modules.json`
//! `{ "version": 1, "enabled": { "<id>": bool } }`; a missing id takes its
//! catalogue default. The installer seeds it from `modules.default.json`
//! (same format) next to the executable; `ORKESTR_MODULES=voice,codex`
//! (only those + the core) or `ORKESTR_MODULES=all` overrides it for a run.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{method, Empty};

/// Id of the always-on core in [`ModuleInfo`] lists.
pub const CORE_ID: &str = "core";

/// Version of `modules.json` / `modules.default.json`.
pub const CONFIG_VERSION: u32 = 1;

/// Kind of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ModuleKind {
    /// The always-on core (one entry, id [`CORE_ID`]).
    Core,
    /// Built into the core process ([`CATALOG`]).
    Builtin,
    /// Third-party module (own process + iframe UI).
    External,
}

/// Runtime state of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ModuleState {
    /// Enabled and started.
    Running,
    /// Enabled but not running (not started yet / stopped by the user's
    /// action, e.g. an external module that is not up).
    Stopped,
    /// Disabled and not running.
    Disabled,
    /// Enabled, but starting it failed (`ModuleInfo.error`).
    Failed,
    /// The change takes effect after Orkestr restarts (the module cannot be
    /// started / stopped safely while the core runs).
    RestartRequired,
    /// Enabled and being started in the background (the core already
    /// answers; calls of the module wait until it is up).
    Starting,
}

/// One module as reported by `modules.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleInfo {
    /// Stable id (`claudeCode`, `voice`, …; [`CORE_ID`] for the core).
    pub id: String,
    /// Kind.
    pub kind: ModuleKind,
    /// Desired state (persisted).
    pub enabled: bool,
    /// Actual state in this process.
    pub state: ModuleState,
    /// Modules this one needs (enabling it enables them).
    pub requires: Vec<String>,
    /// Modules that need this one (catalogue relation, enabled or not).
    pub required_by: Vec<String>,
    /// RPC areas owned by the module (`area` of `area.verb`).
    pub areas: Vec<String>,
    /// Version (built-in modules: the core version).
    pub version: String,
    /// Display name (external modules; built-in names come from the UI's i18n by id).
    pub name: Option<String>,
    /// Description (external modules).
    pub description: Option<String>,
    /// Last start error, when `state` is `failed`.
    pub error: Option<String>,
}

/// `modules.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListModulesResult {
    /// The core first, then built-in modules in catalogue order, then external ones.
    pub modules: Vec<ModuleInfo>,
}

/// `modules.setEnabled` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetModuleEnabledParams {
    /// Module id.
    pub id: String,
    /// Desired state.
    pub enabled: bool,
    /// When disabling: also disable every enabled module that requires this
    /// one. Without it such a call fails with `conflict`, data
    /// `{ "module": id, "requiredBy": [ids] }`. Enabling always enables the
    /// required modules.
    #[serde(default)]
    pub cascade: bool,
}

/// `modules.setEnabled` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetModuleEnabledResult {
    /// Every module after the change (same shape as `modules.list`).
    pub modules: Vec<ModuleInfo>,
    /// Some change takes effect only after a restart.
    pub restart_required: bool,
}

/// `ModulesChanged` event payload (global topic): the module set changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModulesChangedPayload {
    /// Every module after the change.
    pub modules: Vec<ModuleInfo>,
}

method!(/// Every module (core, built-in, external) with its state.
    List, "modules.list", Empty, ListModulesResult);
method!(/// Enables / disables a module (local only).
    SetEnabled, "modules.setEnabled", SetModuleEnabledParams, SetModuleEnabledResult);

// ---------------------------------------------------------------------------
// External modules (stage 4; `orkestr-module-host`, docs/modules/external-modules.md)
// ---------------------------------------------------------------------------
//
// External module ids contain a dot (`publisher.name`); built-in ids never do.
// `modules.setEnabled` with such an id enables / disables the external module
// (starts / stops its backend). Every method below is local-only except the
// module self-service methods (`modules.respond`, `modules.log`,
// `modules.emit`, `modules.status`), which only module connections (scoped
// `okm_…` tokens) may call.
//
// The manifest and install record types are generated by
// `orkestr-module-host` into `@orkestr/module-sdk` (`ModuleManifest`,
// `ModulePreview`, `ExternalModuleStatus`); here they travel as JSON values.

/// A `.orkm` package: a local file path or the package bytes (base64).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModulePackageParams {
    /// Path of a `.orkm` file on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// Package bytes, base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub package_base64: Option<String>,
}

/// `modules.inspect` result: what the install prompt shows (same shape as
/// `ModulePreview` of `@orkestr/module-sdk`). Nothing is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExternalModulePreview {
    /// The manifest (`ModuleManifest` of `@orkestr/module-sdk`): id, name,
    /// publisher, version, requested permissions with reasons, contributions.
    pub manifest: serde_json::Value,
    /// sha256 of the package: pass it back as `acceptedSha256` to install exactly this package.
    pub sha256: String,
    /// Signed by a trusted publisher key.
    pub trusted: bool,
    /// Signer key id (absent = unsigned dev package).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_key_id: Option<String>,
    /// Signer key fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_fingerprint: Option<String>,
    /// Version installed now (the package is an update).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub installed_version: Option<String>,
}

/// `modules.install` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstallModuleParams {
    /// Path of a `.orkm` file on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// Package bytes, base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub package_base64: Option<String>,
    /// `sha256` of the [`ExternalModulePreview`] whose permissions the user
    /// accepted; another package fails with `conflict`.
    pub accepted_sha256: String,
}

/// One external module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleIdParams {
    /// External module id (`publisher.name`).
    pub id: String,
}

/// An external module after an install / start / stop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExternalModuleResult {
    /// The module as `modules.list` reports it.
    pub module: ModuleInfo,
    /// Install record + backend state (`ExternalModuleStatus` of `@orkestr/module-sdk`).
    pub status: serde_json::Value,
}

/// `modules.installed` result: every installed external module with its
/// manifest (the UI builds panels, commands, … from it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstalledModulesResult {
    /// `ExternalModuleStatus` of `@orkestr/module-sdk`, one per module.
    pub modules: Vec<serde_json::Value>,
}

/// `modules.logs` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleLogsParams {
    /// External module id.
    pub id: String,
    /// Newest lines to return (default and max 500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// One line of a module log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleLogLine {
    /// `stdout` / `stderr` of the backend process (`modules.log` lines:
    /// `info` → stdout, `warn` / `error` → stderr with a `[level]` prefix).
    pub stream: String,
    /// Text.
    pub line: String,
}

/// `modules.logs` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleLogsResult {
    /// Oldest first.
    pub lines: Vec<ModuleLogLine>,
}

/// `modules.invoke` params: the module UI asks its own backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InvokeModuleParams {
    /// External module id.
    pub module_id: String,
    /// Handler name in the backend (`greet`, `command:<id>`).
    pub method: String,
    /// Untrusted JSON for the handler.
    #[serde(default)]
    pub params: serde_json::Value,
    /// How long to wait for `modules.respond` (default and max 60000 ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub timeout_ms: Option<u32>,
}

/// `modules.invoke` / `modules.call` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleCallResult {
    /// The handler's / method's JSON result.
    pub result: serde_json::Value,
}

/// `ModuleInvoke` event payload (global topic, ephemeral): delivered **only**
/// to the connections authenticated with that module's token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleInvokePayload {
    /// Target module.
    pub module_id: String,
    /// Answer with `modules.respond { requestId }`.
    pub request_id: String,
    /// Handler name.
    pub method: String,
    /// Untrusted JSON from the module UI.
    pub params: serde_json::Value,
}

/// Error answered by a module backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleErrorBody {
    /// Short code (`not_found`, `bad_request`, …).
    pub code: String,
    /// Message.
    pub message: String,
}

/// `modules.respond` params (module connections only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RespondModuleParams {
    /// `requestId` of the `ModuleInvoke` event.
    pub request_id: String,
    /// Result (when there is no `error`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub result: Option<serde_json::Value>,
    /// Failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<ModuleErrorBody>,
}

/// Level of a `modules.log` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ModuleLogLevel {
    /// Information.
    Info,
    /// Warning.
    Warn,
    /// Error.
    Error,
}

/// `modules.log` params (module connections only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleLogParams {
    /// Level.
    pub level: ModuleLogLevel,
    /// Text (truncated to 4000 characters).
    pub message: String,
}

/// `modules.emit` params (module connections only): an event of the module
/// for its own UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EmitModuleEventParams {
    /// Event name chosen by the module (1–64 chars of `[A-Za-z0-9_.:-]`).
    pub name: String,
    /// JSON payload (max 64 KiB serialized).
    #[serde(default)]
    pub payload: serde_json::Value,
}

/// `ModuleEmitted` event payload (global topic, ephemeral): an event a module
/// backend emitted for its UI. Delivered to the app, never to other modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleEmittedPayload {
    /// Emitting module.
    pub module_id: String,
    /// Event name.
    pub name: String,
    /// Payload.
    pub payload: serde_json::Value,
}

/// `modules.status` result (module connections only): the calling module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleSelfStatus {
    /// Module id.
    pub module_id: String,
    /// Installed version.
    pub version: String,
    /// Enabled by the user.
    pub enabled: bool,
    /// State as `modules.list` reports it.
    pub state: ModuleState,
}

/// `modules.call` params: an RPC call of a module UI, made by the app on the
/// module's behalf and checked against the module's permissions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CallModuleParams {
    /// Calling module.
    pub module_id: String,
    /// Core method (`projects.list`).
    pub method: String,
    /// Its params.
    #[serde(default)]
    pub params: serde_json::Value,
}

/// `ModuleLog` event payload (global topic, ephemeral): new lines of a
/// module log, batched (at most a few events per second per module).
/// Delivered only to local app connections — never to modules or remote
/// devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleLogPayload {
    /// Module whose log grew.
    pub module_id: String,
    /// New lines, oldest first.
    pub lines: Vec<ModuleLogLine>,
    /// Lines dropped from this batch because the module wrote too fast
    /// (still in `modules.logs`, up to its limit).
    #[serde(default)]
    pub dropped: u32,
}

/// Text of a module UI element: the same in every language, or per language
/// (`{ "en": "…", "ru": "…" }`; the app picks its language, then `en`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum ModuleText {
    /// Same text in every language.
    Plain(String),
    /// Per-language text.
    Localized(std::collections::BTreeMap<String, String>),
}

/// `modules.statusItem` params (module connections only): updates one
/// `contributes.statusBar` item of the calling module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleStatusItemParams {
    /// Item id from the manifest (`contributes.statusBar[].id`).
    pub id: String,
    /// New text (absent = unchanged; max 120 characters per language).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<ModuleText>,
    /// New tooltip (absent = unchanged; `""` = none; max 500 characters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tooltip: Option<ModuleText>,
}

/// `ModuleStatusItem` event payload (global topic, ephemeral): a module
/// backend changed one of its status bar items. Delivered only to local app
/// connections. The app drops the override when the backend stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModuleStatusItemPayload {
    /// Module.
    pub module_id: String,
    /// Item id from the manifest.
    pub id: String,
    /// New text (absent = unchanged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<ModuleText>,
    /// New tooltip (absent = unchanged; `""` = none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tooltip: Option<ModuleText>,
}

method!(/// Reads and verifies a `.orkm` package for the install prompt (local only).
    Inspect, "modules.inspect", ModulePackageParams, ExternalModulePreview);
method!(/// Installs / updates an external module whose permissions the user accepted (local only).
    Install, "modules.install", InstallModuleParams, ExternalModuleResult);
method!(/// Stops and removes an external module with its data (local only).
    Uninstall, "modules.uninstall", ModuleIdParams, ListModulesResult);
method!(/// Installed external modules with their manifests (local only).
    Installed, "modules.installed", Empty, InstalledModulesResult);
method!(/// Starts the backend of an enabled external module (local only).
    Start, "modules.start", ModuleIdParams, ExternalModuleResult);
method!(/// Stops the backend of an external module; it stays enabled (local only).
    Stop, "modules.stop", ModuleIdParams, ExternalModuleResult);
method!(/// Last backend output / `modules.log` lines of an external module (local only).
    Logs, "modules.logs", ModuleLogsParams, ModuleLogsResult);
method!(/// Calls a handler of a module backend for its UI (local only; `ModuleInvoke` → `modules.respond`).
    Invoke, "modules.invoke", InvokeModuleParams, ModuleCallResult);
method!(/// Calls a core method for a module UI within the module's permissions (local only).
    Call, "modules.call", CallModuleParams, ModuleCallResult);
method!(/// Answers a `ModuleInvoke` request (module connections only).
    Respond, "modules.respond", RespondModuleParams, Empty);
method!(/// Writes a line into the module log (module connections only).
    Log, "modules.log", ModuleLogParams, Empty);
method!(/// Emits a `ModuleEmitted` event for the module's UI (module connections only).
    Emit, "modules.emit", EmitModuleEventParams, Empty);
method!(/// The calling module's own state (module connections only).
    Status, "modules.status", Empty, ModuleSelfStatus);
method!(/// Updates a status bar item of the calling module (module connections only; `ModuleStatusItem`).
    StatusItem, "modules.statusItem", ModuleStatusItemParams, Empty);

// ---------------------------------------------------------------------------
// Built-in catalogue
// ---------------------------------------------------------------------------

/// A built-in module of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleSpec {
    /// Stable id.
    pub id: &'static str,
    /// Whole RPC areas owned by the module.
    pub areas: &'static [&'static str],
    /// Single methods of a **core** area that belong to the module (the
    /// multi-node parts of `nodes.*` / `models.*`).
    pub methods: &'static [&'static str],
    /// Required modules.
    pub requires: &'static [&'static str],
    /// Enabled on a fresh install.
    pub default_enabled: bool,
}

/// RPC areas of the always-on core.
pub const CORE_AREAS: &[&str] = &[
    "system",
    "projects",
    "events",
    "settings",
    "ui",
    "tasks",
    "providers",
    "agents",
    "templates",
    "manager",
    "teams",
    "pipeline",
    "merge",
    "reviews",
    "consensus",
    "quality",
    "vcs",
    "files",
    "snapshots",
    "terminal",
    "approvals",
    "permissions",
    "emergency",
    "secrets",
    "audit",
    "memory",
    "decisions",
    "knowledge",
    "cost",
    "budgets",
    "models",
    "context",
    "scheduler",
    "pm",
    "replay",
    "robots",
    // Mission Control (`dashboard.snapshot` / `dashboard.health`) is part of the core
    "dashboard",
    "nodes",
    "modules",
];

const fn builtin(
    id: &'static str,
    areas: &'static [&'static str],
    requires: &'static [&'static str],
    default_enabled: bool,
) -> ModuleSpec {
    ModuleSpec { id, areas, methods: &[], requires, default_enabled }
}

/// The built-in modules, in display order.
pub const CATALOG: &[ModuleSpec] = &[
    builtin("claudeCode", &["claudeCode", "claudeEngine"], &[], true),
    // `engines.*` (parallel Claude Code + Codex engines, ADR-0047) is configured from the Codex panel.
    builtin("codex", &["codex", "engines"], &[], true),
    // cursor mode methods are `computer.cursor*` (one wire area).
    builtin("computer", &["computer"], &[], false),
    builtin("voice", &["voice", "jarvis"], &[], true),
    builtin("vscode", &["vscode"], &[], true),
    builtin("editorExtensions", &["extensions", "lsp"], &[], true),
    builtin("deploy", &["deploy", "environments"], &[], true),
    builtin("monitor", &["monitor"], &[], true),
    // the detective reads the monitor when it runs, but works without it.
    builtin("detective", &["detective"], &[], true),
    builtin("remote", &["remote", "devices", "push"], &[], false),
    // sync talks to the gateway with the remote-access credentials.
    builtin("sync", &["sync"], &["remote"], false),
    // multi-node: worker protocol, remote jobs, enrollment; node links ride the
    // remote-access tunnel and the core identity key loaded by `remote`.
    ModuleSpec {
        id: "cluster",
        areas: &["node", "jobs"],
        methods: &["nodes.enroll", "nodes.revoke", "nodes.drain", "nodes.setPolicy", "models.distribute"],
        requires: &["remote"],
        default_enabled: false,
    },
    builtin("plugins", &["plugins", "widgets"], &[], true),
    builtin("marketplace", &["marketplace"], &["plugins"], true),
    builtin("dashboards", &["dashboards"], &[], true),
    builtin("architecture", &["architecture"], &[], true),
    builtin("benchmarks", &["benchmarks"], &[], true),
];

/// The catalogue entry of `id`.
#[must_use]
pub fn spec(id: &str) -> Option<&'static ModuleSpec> {
    CATALOG.iter().find(|m| m.id == id)
}

/// The built-in module that owns `method` (`area.verb`); `None` for core
/// methods (and unknown areas).
#[must_use]
pub fn module_of_method(method: &str) -> Option<&'static ModuleSpec> {
    if let Some(m) = CATALOG.iter().find(|m| m.methods.contains(&method)) {
        return Some(m);
    }
    let area = method.split_once('.').map_or(method, |(a, _)| a);
    CATALOG.iter().find(|m| m.areas.contains(&area))
}

/// Ids of the catalogue modules that require `id`.
#[must_use]
pub fn required_by(id: &str) -> Vec<&'static str> {
    CATALOG.iter().filter(|m| m.requires.contains(&id)).map(|m| m.id).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::methods::registry;

    fn registry_areas() -> BTreeSet<&'static str> {
        registry().iter().map(|m| m.name.split_once('.').unwrap().0).collect()
    }

    /// Areas and single methods of module crates (`crates/modules/<id>`)
    /// are not in the core registry; `orkestr-app` checks every catalogue
    /// area / method against core + module methods
    /// (`catalogue_areas_have_methods`).
    #[test]
    fn catalogue_areas_exist_in_the_registry() {
        let areas = registry_areas();
        let names: BTreeSet<&str> = registry().iter().map(|m| m.name).collect();
        for m in CATALOG {
            for meth in m.methods {
                assert!(!names.contains(meth), "module {}: `{meth}` is still a core method", m.id);
                let area = meth.split_once('.').unwrap().0;
                assert!(CORE_AREAS.contains(&area), "module {}: `{meth}` must split a core area", m.id);
            }
        }
        for a in CORE_AREAS {
            assert!(areas.contains(a), "core area `{a}` has no registered method");
        }
    }

    #[test]
    fn every_registered_area_is_core_or_exactly_one_module() {
        for area in registry_areas() {
            let owners: Vec<&str> = CATALOG.iter().filter(|m| m.areas.contains(&area)).map(|m| m.id).collect();
            let core = CORE_AREAS.contains(&area);
            match (core, owners.len()) {
                (true, 0) | (false, 1) => {}
                _ => panic!("area `{area}`: core={core}, modules={owners:?} (must be core xor exactly one module)"),
            }
        }
        // single methods: at most one owner each
        let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for m in CATALOG {
            for meth in m.methods {
                owners.entry(meth).or_default().push(m.id);
            }
        }
        for (meth, o) in owners {
            assert_eq!(o.len(), 1, "method `{meth}` owned by {o:?}");
        }
    }

    #[test]
    fn modules_area_is_core_and_ids_are_unique() {
        assert!(module_of_method("modules.list").is_none());
        assert!(module_of_method("modules.setEnabled").is_none());
        let ids: BTreeSet<&str> = CATALOG.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), CATALOG.len(), "duplicate module ids");
        assert!(!ids.contains(CORE_ID));
        for m in CATALOG {
            for r in m.requires {
                assert!(ids.contains(r), "module {} requires unknown `{r}`", m.id);
                assert_ne!(r, &m.id);
            }
        }
    }

    #[test]
    fn requirements_are_acyclic() {
        fn visit(id: &str, stack: &mut Vec<String>) {
            assert!(!stack.iter().any(|s| s == id), "cycle: {stack:?} -> {id}");
            stack.push(id.to_owned());
            for r in spec(id).unwrap().requires {
                visit(r, stack);
            }
            stack.pop();
        }
        for m in CATALOG {
            visit(m.id, &mut Vec::new());
        }
    }

    #[test]
    fn method_lookup() {
        assert_eq!(module_of_method("computer.cursorStart").map(|m| m.id), Some("computer"));
        assert_eq!(module_of_method("jarvis.chat").map(|m| m.id), Some("voice"));
        assert_eq!(module_of_method("nodes.enroll").map(|m| m.id), Some("cluster"));
        assert_eq!(module_of_method("nodes.list").map(|m| m.id), None);
        assert_eq!(module_of_method("node.hello").map(|m| m.id), Some("cluster"));
        assert_eq!(module_of_method("models.distribute").map(|m| m.id), Some("cluster"));
        assert_eq!(module_of_method("models.list").map(|m| m.id), None);
        assert_eq!(module_of_method("projects.list").map(|m| m.id), None);
        assert_eq!(module_of_method("dashboard.snapshot").map(|m| m.id), None);
        assert_eq!(module_of_method("dashboards.list").map(|m| m.id), Some("dashboards"));
        assert_eq!(required_by("plugins"), vec!["marketplace"]);
        assert_eq!(required_by("remote"), vec!["sync", "cluster"]);
    }

    #[test]
    fn wire_shapes() {
        assert_eq!(serde_json::to_value(ModuleState::RestartRequired).unwrap(), "restartRequired");
        assert_eq!(serde_json::to_value(ModuleKind::Builtin).unwrap(), "builtin");
        let p: SetModuleEnabledParams =
            serde_json::from_value(serde_json::json!({"id": "voice", "enabled": false})).unwrap();
        assert!(!p.cascade);
        let r = SetModuleEnabledResult { modules: vec![], restart_required: true };
        assert_eq!(serde_json::to_value(r).unwrap(), serde_json::json!({"modules": [], "restartRequired": true}));
    }
}
