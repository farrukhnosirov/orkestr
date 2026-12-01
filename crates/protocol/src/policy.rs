//! Per-method access policy for remote callers (Phase 4, ADR-0030).
//!
//! Every RPC method in [`crate::methods::registry()`] has a [`MethodPolicy`]:
//! the minimum [`Role`] a remote device needs, whether the method is
//! reachable only from the local machine, whether a fresh passkey assertion
//! (step-up) is required, and the rate-limit bucket it draws from.
//!
//! [`policy_for`] returns `None` for unknown methods; the dispatcher treats
//! `None` as **forbidden** (fail closed). Local callers (`Principal::Local` in
//! the core) are not restricted by these policies.
//!
//! The table is built from explicit per-method overrides plus per-area
//! defaults keyed on the verb (read-like verbs → `Viewer`/`Read`, everything
//! else → `Operator`/`Write`). Anything that touches host credentials, the
//! host desktop or the remote-access configuration itself is `local_only`.

use std::collections::{BTreeMap, HashSet};
use std::sync::{OnceLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Role of a paired remote device (ordered: `Viewer < Operator < Admin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Role {
    /// Read-only access.
    Viewer,
    /// Can run tasks, write files, resolve approvals.
    Operator,
    /// Can also manage devices and security settings.
    Admin,
}

/// Whether a fresh passkey assertion is required before the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum StepUp {
    /// Never required.
    Never,
    /// Always required.
    Always,
    /// Required when the concrete call is dangerous (e.g. a dangerous
    /// approval, a destructive VCS/rollback operation); the handler decides.
    WhenDangerous,
}

/// Rate-limit bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RateClass {
    /// Cheap reads.
    Read,
    /// Mutations.
    Write,
    /// Calls that start costly work (agents, LLM calls, builds).
    Expensive,
    /// Authentication / pairing / step-up attempts.
    Auth,
    /// Emergency controls: never throttled below a usable floor.
    Emergency,
    /// Node protocol traffic from a coordinator (heartbeats, job control, blob
    /// chunks; Phase 6): high budget, coordinator principals only.
    Node,
}

/// Access policy of one method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MethodPolicy {
    /// Minimum role of a remote caller.
    pub min_role: Role,
    /// Only callable from the local machine.
    pub local_only: bool,
    /// Step-up requirement.
    pub step_up: StepUp,
    /// Rate-limit bucket.
    pub rate_class: RateClass,
    /// Worker-side node protocol method: only a paired **coordinator** principal
    /// may call it (Phase 6, ADR-0033); the handler also checks the job's trust need.
    #[serde(default)]
    pub coordinator_only: bool,
}

impl MethodPolicy {
    /// A policy that is neither local-only nor coordinator-only.
    pub const fn new(min_role: Role, step_up: StepUp, rate_class: RateClass) -> Self {
        Self { min_role, local_only: false, step_up, rate_class, coordinator_only: false }
    }
    /// Reads: every role, `Read` bucket.
    pub const fn read() -> Self {
        Self::new(Role::Viewer, StepUp::Never, RateClass::Read)
    }
    /// Mutations: operators, `Write` bucket.
    pub const fn write() -> Self {
        Self::new(Role::Operator, StepUp::Never, RateClass::Write)
    }
    /// Costly work (agents, LLM calls, builds): operators, `Expensive` bucket.
    pub const fn expensive() -> Self {
        Self::new(Role::Operator, StepUp::Never, RateClass::Expensive)
    }
    /// Possibly destructive: operators, step-up when the concrete call is dangerous.
    pub const fn dangerous() -> Self {
        Self::new(Role::Operator, StepUp::WhenDangerous, RateClass::Write)
    }
    /// Admins with a fresh passkey assertion.
    pub const fn admin_step_up() -> Self {
        Self::new(Role::Admin, StepUp::Always, RateClass::Write)
    }
    /// Stopping work is always safe: every role may call it (remote-access.md §3).
    pub const fn emergency() -> Self {
        Self::new(Role::Viewer, StepUp::Never, RateClass::Emergency)
    }
    /// Only from this machine (host credentials, host desktop, remote-access setup).
    pub const fn local() -> Self {
        Self {
            min_role: Role::Admin,
            local_only: true,
            step_up: StepUp::Always,
            rate_class: RateClass::Write,
            coordinator_only: false,
        }
    }
    /// Worker side of the node protocol (called by the coordinator core).
    pub const fn worker() -> Self {
        Self {
            min_role: Role::Operator,
            local_only: false,
            step_up: StepUp::Never,
            rate_class: RateClass::Node,
            coordinator_only: true,
        }
    }
}

/// Verbs that only read state.
const READ_VERBS: &[&str] = &[
    "list",
    "get",
    "status",
    "health",
    "info",
    "graph",
    "history",
    "diff",
    "log",
    "show",
    "branches",
    "worktrees",
    "stat",
    "read",
    "search",
    "find",
    "summary",
    "byDimension",
    "timeseries",
    "records",
    "budgetsList",
    "budgetsCheck",
    "effectiveRules",
    "decisionsList",
    "decisionsGet",
    "knowledgeList",
    "knowledgeSearch",
    "checks",
    "resumeSummary",
    "resources",
    "transcript",
    "handoffList",
    "stats",
    "config",
    "runs",
    "getRun",
    "gates",
    "getProfile",
    "detect",
    "evaluate",
    "map",
    "timeline",
    "step",
    "policy",
    "preview",
    "explain",
    "models",
    "agents",
    "getConfig",
    "themes",
    "device",
    "snapshot",
    "logs",
    "listExtensions",
    "commands",
    "tasks",
    "details",
    "icon",
    "readme",
    "theme",
    "iconTheme",
    "readAsset",
    "languageConfig",
    "snippets",
    "getPrefs",
    "servers",
    "sessions",
    "capabilities",
    "usage",
    "contextUsage",
    "mcpStatus",
    "kinds",
    "getManager",
    "getRouting",
    "sources",
    "shells",
    "mergePreview",
    "check",
    "getMode",
    "replay",
    "checkUpdate",
    "vapidKey",
    "listConflicts",
    "resume",
];

/// Explicit per-method policies (checked before area defaults).
fn explicit(method: &str) -> Option<MethodPolicy> {
    let p = match method {
        // --- remote access (Phase 4) -------------------------------------------------------
        "remote.enable" | "devices.startPairing" | "devices.approve" => MethodPolicy::local(),
        "remote.disable" | "remote.revokeAllSessions" => MethodPolicy::emergency(),
        "devices.revoke" => MethodPolicy::admin_step_up(),
        "devices.registerStepUp" => MethodPolicy::new(Role::Operator, StepUp::Never, RateClass::Auth),
        // --- sync (Phase 4) ---------------------------------------------------------------
        "sync.configure" | "sync.rotateKeys" => MethodPolicy::local(),
        "sync.now" | "sync.continueOn" | "sync.resolveConflict" => MethodPolicy::write(),
        // --- push (Phase 4) ---------------------------------------------------------------
        "push.subscribe" | "push.unsubscribe" | "push.registerNative" => {
            MethodPolicy::new(Role::Viewer, StepUp::Never, RateClass::Write)
        }
        "push.test" => MethodPolicy::write(),
        // --- multi-node (Phase 6) -------------------------------------------------------------
        "nodes.enroll" | "nodes.revoke" => MethodPolicy::admin_step_up(),
        "nodes.drain" | "nodes.setPolicy" | "jobs.submit" | "jobs.migrate" | "jobs.cancel" => MethodPolicy::write(),
        "models.import" | "models.distribute" => MethodPolicy::expensive(),
        "node.hello" | "node.heartbeat" | "jobs.offer" | "jobs.drain" | "node.jobCancel" | "node.blobHas"
        | "node.blobPut" | "node.blobGet" | "node.modelInstall" => MethodPolicy::worker(),
        // --- ecosystem (Phase 7, ADR-0034 / 0040 / 0041 / 0042) ------------------------------
        "plugins.install"
        | "plugins.grant"
        | "plugins.enable"
        | "plugins.setSafeMode"
        | "marketplace.publish"
        | "marketplace.trustKey"
        | "marketplace.addSource"
        | "marketplace.removeSource"
        | "marketplace.untrustKey"
        | "marketplace.install"
        | "marketplace.uninstall"
        | "detective.setSettings"
        | "monitor.sourceAdd"
        | "monitor.sourceRemove" => MethodPolicy::local(),
        "monitor.ruleUpsert" | "monitor.ruleDelete" | "monitor.closeAlert" => MethodPolicy::write(),
        "plugins.disable" | "plugins.killAll" | "deploy.cancel" | "detective.cancel" => MethodPolicy::emergency(),
        "deploy.start" | "deploy.rollback" | "detective.approveMerge" => MethodPolicy::dangerous(),
        "detective.open" | "detective.approveFix" | "plugins.invoke" | "monitor.checkRun" => MethodPolicy::expensive(),
        "environments.update" | "environments.delete" => MethodPolicy::admin_step_up(),
        // webhook: local callers or an operator token; plain write bucket
        "monitor.ingest" => MethodPolicy::write(),
        // reads whose verbs are not in READ_VERBS (widget data bindings need Read class)
        "marketplace.sources"
        | "codex.limits"
        | "codex.models"
        | "codex.threads"
        | "codex.transcript"
        | "marketplace.keys"
        | "marketplace.installed"
        | "widgets.bundle"
        | "deploy.adapters"
        | "deploy.plan"
        | "monitor.overview"
        | "monitor.metrics"
        | "monitor.checksList"
        | "monitor.logSources"
        | "monitor.alerts"
        | "monitor.rules"
        | "detective.settings" => MethodPolicy::read(),
        // --- modules (Orkestr 2.0): switching parts of the product is this machine's choice --
        "modules.setEnabled" => MethodPolicy::local(),
        // external modules: installing / running third-party code and the UI bridge stay local
        "modules.inspect" | "modules.install" | "modules.uninstall" | "modules.installed" | "modules.start"
        | "modules.stop" | "modules.logs" | "modules.invoke" | "modules.call" => MethodPolicy::local(),
        // module self-service (module token connections only; the handlers refuse anyone else)
        "modules.respond" | "modules.log" | "modules.emit" => MethodPolicy::write(),
        "modules.status" => MethodPolicy::read(),
        // --- emergency ----------------------------------------------------------------------
        "emergency.status" => MethodPolicy::read(),
        // the audit log reveals every resource name: admins only
        "audit.list" => MethodPolicy::new(Role::Admin, StepUp::Never, RateClass::Read),
        "emergency.reset" => MethodPolicy::local(),
        // --- security-sensitive ---------------------------------------------------------------
        // (voice / computer / jarvis policies live in their module crates, `orkestr-mod-*`)
        "providers.setCredential"
        | "providers.clearCredential"
        | "providers.create"
        | "providers.update"
        | "providers.delete" => MethodPolicy::local(),
        "permissions.set" | "permissions.delete" | "permissions.setMode" => MethodPolicy::admin_step_up(),
        "approvals.resolve" => MethodPolicy::dangerous(),
        "settings.update" => MethodPolicy::admin_step_up(),
        // host desktop / host binaries
        "files.openExternal"
        | "claudeCode.loginInTerminal"
        | "claudeCode.setBinaryPath"
        | "claudeCode.openInTerminal"
        | "codex.install"
        | "codex.login"
        | "codex.loginCancel"
        | "codex.logout"
        | "codex.openInTerminal"
        | "engines.setConfig"
        | "nodes.power" => MethodPolicy::local(),
        // they point the core at any folder of the host (a project root / clone
        // target): from a remote device that is host-wide file access, beyond
        // the remote-terminal switch (`projects.update {rootPath}` is refused
        // remotely by the core's authorization too)
        "projects.create" | "vcs.clone" => MethodPolicy::local(),
        // destructive
        "vcs.discard"
        | "vcs.deleteBranch"
        | "vcs.removeWorktree"
        | "vcs.merge"
        | "files.delete"
        | "snapshots.rollbackWorkspace"
        | "snapshots.rollbackTask"
        | "snapshots.restoreFile"
        | "snapshots.delete"
        | "merge.execute"
        | "projects.delete"
        | "tasks.delete" => MethodPolicy::dangerous(),
        // expensive
        "manager.chat"
        | "manager.run"
        | "manager.plan"
        | "agents.spawn"
        | "reviews.request"
        | "reviews.adversarial"
        | "consensus.run"
        | "quality.run"
        | "pipeline.start"
        | "memory.knowledgeReindex"
        | "architecture.refresh"
        | "pm.draft"
        | "terminal.run"
        | "terminal.execLine"
        | "claudeCode.send"
        | "claudeCode.start"
        | "codex.send"
        | "codex.start"
        | "codex.compact"
        | "tasks.retry" => MethodPolicy::expensive(),
        // stopping work is always allowed to operators, never throttled
        "agents.stop"
        | "manager.cancel"
        | "manager.chatCancel"
        | "quality.cancel"
        | "claudeCode.interrupt"
        | "claudeCode.stop"
        | "codex.interrupt"
        | "codex.stop" => MethodPolicy::emergency(),
        _ => return None,
    };
    Some(p)
}

/// Area defaults.
fn area_default(area: &str, verb: &str) -> MethodPolicy {
    match area {
        // credentials, host processes and host-wide installs stay local
        "secrets" | "vscode" | "extensions" | "lsp" | "claudeEngine" => MethodPolicy::local(),
        // emergency stop controls
        "emergency" => MethodPolicy::emergency(),
        // worker side of the node protocol (Phase 6)
        "node" => MethodPolicy::worker(),
        _ if READ_VERBS.contains(&verb) => MethodPolicy::read(),
        _ => MethodPolicy::write(),
    }
}

fn known_methods() -> &'static HashSet<&'static str> {
    static KNOWN: OnceLock<HashSet<&'static str>> = OnceLock::new();
    KNOWN.get_or_init(|| crate::methods::registry().iter().map(|m| m.name).collect())
}

/// Policy of `method`; `None` for unknown methods (→ forbidden, fail closed).
///
/// Core methods ([`crate::methods::registry`]) use the tables of this file;
/// methods of built-in module crates use the policies those crates
/// registered with [`register_module_methods`] when the core started.
#[must_use]
pub fn policy_for(method: &str) -> Option<MethodPolicy> {
    if !known_methods().contains(method) {
        return module_table().read().unwrap_or_else(PoisonError::into_inner).get(method).map(|e| e.policy);
    }
    if let Some(p) = explicit(method) {
        return Some(p);
    }
    let (area, verb) = method.split_once('.')?;
    Some(area_default(area, verb))
}

/// The verb default of a method without an explicit policy: read-like verbs
/// ([`READ_VERBS`]) → [`MethodPolicy::read`], everything else →
/// [`MethodPolicy::write`]. Module crates use it for their plain methods.
#[must_use]
pub fn verb_default(method: &str) -> MethodPolicy {
    let verb = method.split_once('.').map_or(method, |(_, v)| v);
    if READ_VERBS.contains(&verb) {
        MethodPolicy::read()
    } else {
        MethodPolicy::write()
    }
}

// ---------------------------------------------------------------------------
// Methods of built-in module crates (Orkestr 2.0, stage 3)
// ---------------------------------------------------------------------------

/// A method contributed by a built-in module crate (`crates/modules/<id>`):
/// its descriptor (TS generation, router coverage) and its access policy.
#[derive(Debug, Clone, Copy)]
pub struct ModuleMethod {
    /// Type-erased method description.
    pub descriptor: crate::methods::MethodDescriptor,
    /// Access policy of remote callers (and module tokens).
    pub policy: MethodPolicy,
}

impl ModuleMethod {
    /// Method `M` with `policy`.
    #[must_use]
    pub fn of<M: crate::methods::Method>(policy: MethodPolicy) -> Self {
        Self { descriptor: crate::methods::MethodDescriptor::of::<M>(), policy }
    }

    /// Wire name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.descriptor.name
    }
}

/// One registered module method.
#[derive(Debug, Clone, Copy)]
struct ModuleEntry {
    module: &'static str,
    policy: MethodPolicy,
}

fn module_table() -> &'static RwLock<BTreeMap<&'static str, ModuleEntry>> {
    static TABLE: OnceLock<RwLock<BTreeMap<&'static str, ModuleEntry>>> = OnceLock::new();
    TABLE.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Registers the methods of built-in module `module` so [`policy_for`] knows
/// them (process-global; the core calls it for every linked module at
/// start). Registering the same table again is a no-op.
///
/// # Errors
/// A method is a core method, is registered by another module, or is
/// registered again with a different policy.
pub fn register_module_methods(module: &'static str, methods: &[ModuleMethod]) -> Result<(), String> {
    let mut table = module_table().write().unwrap_or_else(PoisonError::into_inner);
    for m in methods {
        let name = m.name();
        if known_methods().contains(name) {
            return Err(format!("module `{module}`: `{name}` is a core method"));
        }
        if let Some(prev) = table.get(name) {
            if prev.module != module || prev.policy != m.policy {
                return Err(format!("module `{module}`: `{name}` is already registered by `{}`", prev.module));
            }
        }
    }
    for m in methods {
        table.insert(m.name(), ModuleEntry { module, policy: m.policy });
    }
    Ok(())
}

/// `(method, module)` of every method registered by a module crate (sorted by method).
#[must_use]
pub fn module_methods() -> Vec<(&'static str, &'static str)> {
    module_table().read().unwrap_or_else(PoisonError::into_inner).iter().map(|(n, e)| (*n, e.module)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_method_has_a_policy() {
        for m in crate::methods::registry() {
            assert!(policy_for(m.name).is_some(), "no policy for {}", m.name);
        }
    }

    #[test]
    fn module_methods_are_registered_once() {
        use crate::methods::Method;
        #[derive(Debug, Clone, Copy, Default)]
        struct Probe;
        impl Method for Probe {
            const NAME: &'static str = "zzprobe.run";
            type Params = crate::methods::Empty;
            type Result = crate::methods::Empty;
        }
        assert_eq!(policy_for("zzprobe.run"), None);
        let table = [ModuleMethod::of::<Probe>(MethodPolicy::local())];
        register_module_methods("zzprobe", &table).unwrap();
        register_module_methods("zzprobe", &table).unwrap();
        assert!(policy_for("zzprobe.run").unwrap().local_only);
        assert!(module_methods().contains(&("zzprobe.run", "zzprobe")));
        assert!(register_module_methods("other", &table).is_err(), "one owner per method");
        assert!(register_module_methods("zzprobe", &[ModuleMethod::of::<Probe>(MethodPolicy::read())]).is_err());
        let core = [ModuleMethod::of::<crate::methods::system::Health>(MethodPolicy::read())];
        assert!(register_module_methods("zzprobe", &core).is_err(), "core methods stay core");
        assert_eq!(verb_default("x.list"), MethodPolicy::read());
        assert_eq!(verb_default("x.save"), MethodPolicy::write());
    }

    #[test]
    fn codex_methods_follow_the_claude_code_panel() {
        for m in ["codex.install", "codex.login", "codex.logout", "codex.openInTerminal", "engines.setConfig"] {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        for m in ["codex.send", "codex.start", "codex.compact"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Expensive, "{m}");
        }
        for m in ["codex.interrupt", "codex.stop"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Emergency, "{m}");
        }
        for m in ["codex.status", "codex.limits", "codex.models", "codex.threads", "engines.status"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Viewer, "{m}");
        }
        assert_eq!(policy_for("codex.respondApproval").unwrap().min_role, Role::Operator);
    }

    #[test]
    fn unknown_methods_fail_closed() {
        assert_eq!(policy_for("nope.nothing"), None);
        assert_eq!(policy_for(""), None);
    }

    #[test]
    fn phase4_methods_follow_the_plan() {
        let local = ["remote.enable", "devices.startPairing", "devices.approve", "sync.configure", "sync.rotateKeys"];
        for m in local {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        for m in ["remote.disable", "remote.revokeAllSessions", "emergency.stopAll"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Emergency, "{m}");
        }
        for m in ["remote.status", "devices.list", "sync.status", "sync.resume", "sync.listConflicts", "push.vapidKey"]
        {
            let p = policy_for(m).unwrap();
            assert_eq!(p.min_role, Role::Viewer, "{m}");
            assert!(!p.local_only, "{m}");
        }
        for m in ["sync.now", "sync.continueOn", "sync.resolveConflict", "push.test", "devices.registerStepUp"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Operator, "{m}");
        }
        for m in ["emergency.stopAll", "agents.stop", "remote.disable"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Viewer, "{m}: stopping is allowed to every role");
        }
        let native = policy_for("push.registerNative").unwrap();
        assert_eq!(
            (native.min_role, native.step_up, native.rate_class),
            (Role::Viewer, StepUp::Never, RateClass::Write)
        );
        assert!(!native.local_only);
        let revoke = policy_for("devices.revoke").unwrap();
        assert_eq!((revoke.min_role, revoke.step_up), (Role::Admin, StepUp::Always));
    }

    #[test]
    fn phase6_methods_follow_the_plan() {
        let worker = [
            "node.hello",
            "node.heartbeat",
            "jobs.offer",
            "jobs.drain",
            "node.jobCancel",
            "node.blobHas",
            "node.blobPut",
            "node.blobGet",
            "node.modelInstall",
        ];
        for m in worker {
            let p = policy_for(m).unwrap();
            assert!(p.coordinator_only, "{m} must be coordinator-only");
            assert!(!p.local_only, "{m}");
            assert_eq!(p.rate_class, RateClass::Node, "{m}");
        }
        for m in ["nodes.enroll", "nodes.revoke"] {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.step_up), (Role::Admin, StepUp::Always), "{m}");
        }
        let ui = [
            "nodes.drain",
            "nodes.setPolicy",
            "jobs.submit",
            "jobs.migrate",
            "jobs.cancel",
            "models.import",
            "models.distribute",
        ];
        for m in ui {
            let p = policy_for(m).unwrap();
            assert_eq!(p.min_role, Role::Operator, "{m}");
            assert!(!p.coordinator_only && !p.local_only, "{m}");
        }
        for m in ["nodes.list", "jobs.list", "jobs.get", "models.list"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Viewer, "{m}");
        }
        // no other method is coordinator-only
        for m in crate::methods::registry() {
            assert_eq!(policy_for(m.name).unwrap().coordinator_only, worker.contains(&m.name), "{}", m.name);
        }
    }

    #[test]
    fn phase7_methods_follow_the_plan() {
        let local = [
            "plugins.install",
            "plugins.grant",
            "plugins.enable",
            "plugins.setSafeMode",
            "marketplace.publish",
            "marketplace.trustKey",
            "marketplace.addSource",
            "marketplace.removeSource",
            "marketplace.untrustKey",
            "marketplace.install",
            "marketplace.uninstall",
            "detective.setSettings",
            "monitor.sourceAdd",
            "monitor.sourceRemove",
        ];
        for m in local {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        for m in ["plugins.disable", "plugins.killAll", "deploy.cancel", "detective.cancel"] {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.rate_class), (Role::Viewer, RateClass::Emergency), "{m}");
        }
        for m in ["deploy.start", "deploy.rollback", "detective.approveMerge"] {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.step_up), (Role::Operator, StepUp::WhenDangerous), "{m}");
        }
        for m in ["detective.open", "detective.approveFix", "plugins.invoke", "monitor.checkRun"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Expensive, "{m}");
        }
        for m in ["environments.update", "environments.delete"] {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.step_up), (Role::Admin, StepUp::Always), "{m}");
        }
        let ingest = policy_for("monitor.ingest").unwrap();
        assert_eq!(ingest.rate_class, RateClass::Write);
        assert!(!ingest.local_only);
        let reads = [
            "plugins.list",
            "plugins.get",
            "plugins.logs",
            "marketplace.sources",
            "marketplace.search",
            "marketplace.get",
            "marketplace.keys",
            "marketplace.installed",
            "dashboards.list",
            "dashboards.get",
            "widgets.list",
            "widgets.bundle",
            "environments.list",
            "deploy.adapters",
            "deploy.plan",
            "deploy.list",
            "deploy.get",
            "deploy.logs",
            "monitor.overview",
            "monitor.metrics",
            "monitor.checksList",
            "monitor.logSources",
            "monitor.logs",
            "monitor.alerts",
            "detective.list",
            "detective.get",
            "monitor.rules",
            "detective.settings",
        ];
        for m in reads {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.rate_class), (Role::Viewer, RateClass::Read), "{m}");
            assert!(!p.local_only, "{m}");
        }
        for m in ["dashboards.save", "dashboards.delete", "environments.create", "monitor.checkUpsert"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Operator, "{m}");
        }
        for m in ["monitor.ruleUpsert", "monitor.ruleDelete"] {
            let p = policy_for(m).unwrap();
            assert_eq!((p.min_role, p.rate_class, p.local_only), (Role::Operator, RateClass::Write, false), "{m}");
        }
    }

    #[test]
    fn credentials_are_local_only() {
        for m in ["secrets.set", "secrets.list", "providers.setCredential", "providers.clearCredential"] {
            assert!(policy_for(m).unwrap().local_only, "{m}");
        }
    }

    #[test]
    fn choosing_host_folders_is_local_only() {
        for m in ["projects.create", "vcs.clone"] {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
    }

    #[test]
    fn modules_methods_follow_the_plan() {
        let list = policy_for("modules.list").unwrap();
        assert_eq!((list.min_role, list.rate_class, list.local_only), (Role::Viewer, RateClass::Read, false));
        let set = policy_for("modules.setEnabled").unwrap();
        assert!(set.local_only);
        assert_eq!(set.rate_class, RateClass::Write);
        for m in [
            "modules.inspect",
            "modules.install",
            "modules.uninstall",
            "modules.installed",
            "modules.start",
            "modules.stop",
            "modules.logs",
            "modules.invoke",
            "modules.call",
        ] {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        for m in ["modules.respond", "modules.log", "modules.emit", "modules.status"] {
            assert!(!policy_for(m).unwrap().local_only, "{m} is module self-service");
        }
    }

    #[test]
    fn roles_are_ordered() {
        assert!(Role::Viewer < Role::Operator && Role::Operator < Role::Admin);
    }
}
