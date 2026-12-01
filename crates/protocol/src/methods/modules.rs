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

    #[test]
    fn catalogue_areas_exist_in_the_registry() {
        let areas = registry_areas();
        let names: BTreeSet<&str> = registry().iter().map(|m| m.name).collect();
        for m in CATALOG {
            for a in m.areas {
                assert!(areas.contains(a), "module {}: area `{a}` has no registered method", m.id);
            }
            for meth in m.methods {
                assert!(names.contains(meth), "module {}: method `{meth}` is not registered", m.id);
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
