//! # orkestr-app
//!
//! The build crate of Orkestr (Orkestr 2.0 stage 3): the core
//! (`orkestr-core`) plus every built-in module crate (`crates/modules/<id>`).
//! Hosts start Orkestr through [`start`] — the desktop shell and the
//! headless `orkestrd` (`src/bin/orkestrd.rs`).
//!
//! Editing a module crate rebuilds that crate, this one and the final link;
//! the core is not rebuilt. A new module crate is added in three places:
//! `Cargo.toml` (dependency), [`builtin_modules`] (catalogue order) and —
//! nothing else: its methods reach `methods.ts`, the router and the policy
//! table through [`orkestr_core::Module`].
#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::sync::Arc;

pub use orkestr_core::{CoreConfig, CoreError, CoreHandle, Module};
use orkestr_protocol::methods::MethodDescriptor;

/// Every built-in module crate linked into the product, in catalogue order.
#[must_use]
pub fn builtin_modules() -> Vec<Arc<dyn Module>> {
    vec![
        orkestr_mod_claude_code::ClaudeCodeModule::linked(),
        orkestr_mod_codex::CodexModule::linked(),
        orkestr_mod_computer::ComputerModule::linked(),
        orkestr_mod_voice::VoiceModule::linked(),
        orkestr_mod_vscode::VsCodeModule::linked(),
        orkestr_mod_editor_extensions::EditorExtensionsModule::linked(),
        orkestr_mod_deploy::DeployModule::linked(),
        orkestr_mod_monitor::MonitorModule::linked(),
        orkestr_mod_detective::DetectiveModule::linked(),
        orkestr_mod_remote::RemoteModule::linked(),
        orkestr_mod_sync::SyncModule::linked(),
        orkestr_mod_cluster::ClusterModule::linked(),
        orkestr_mod_plugins::PluginsModule::linked(),
        orkestr_mod_marketplace::MarketplaceModule::linked(),
        orkestr_mod_dashboards::DashboardsModule::linked(),
        orkestr_mod_architecture::ArchitectureModule::linked(),
        orkestr_mod_benchmarks::BenchmarksModule::linked(),
    ]
}

/// Starts the core with every built-in module crate.
///
/// # Errors
/// As [`orkestr_core::start_with`].
pub async fn start(config: CoreConfig) -> Result<CoreHandle, CoreError> {
    orkestr_core::start_with(config, builtin_modules()).await
}

/// Every RPC method of the product: the core registry, then each module
/// crate's methods (TypeScript `Methods` map, coverage tests).
#[must_use]
pub fn all_methods() -> Vec<MethodDescriptor> {
    let mut all = orkestr_protocol::methods::registry();
    for m in builtin_modules() {
        all.extend(m.methods().into_iter().map(|m| m.descriptor));
    }
    all
}

/// Every migration id this build knows: the core's, then the module crates'
/// (what update / downgrade checks must compare a database with).
#[must_use]
pub fn migration_ids() -> Vec<&'static str> {
    orkestr_core::migrations::all_with(&builtin_modules()).iter().map(|m| m.id).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use orkestr_protocol::methods::modules::{module_of_method, CATALOG, CORE_AREAS};
    use orkestr_protocol::policy::{module_methods, policy_for};
    use orkestr_protocol::{RateClass, Role, StepUp};

    use super::*;

    fn registered() -> Vec<Arc<dyn Module>> {
        let modules = builtin_modules();
        for m in &modules {
            orkestr_core::module_api::validate_and_register(m.as_ref()).unwrap();
        }
        modules
    }

    /// After every module registered: each router method has a policy and
    /// each policy-bearing method has a handler; router == core + modules.
    #[test]
    fn router_methods_and_policies_match() {
        let modules = registered();
        let router = orkestr_core::rpc::build_router_with(&modules);
        let routed: BTreeSet<&str> = router.methods().into_iter().collect();
        let declared: BTreeSet<&str> = all_methods().iter().map(|m| m.name).collect();
        assert_eq!(routed, declared, "router and core + module methods must list the same methods");
        assert_eq!(declared.len(), all_methods().len(), "duplicate method names");
        for m in &routed {
            assert!(policy_for(m).is_some(), "no policy for {m}");
        }
        for (m, module) in module_methods() {
            if module.starts_with("zz") {
                continue; // test probes of orkestr-protocol run in other processes only
            }
            assert!(routed.contains(m), "{m} (module {module}) has a policy but no handler");
            assert_eq!(module_of_method(m).map(|s| s.id), Some(module), "{m}");
        }
    }

    #[test]
    fn catalogue_areas_have_methods() {
        let names: Vec<&'static str> = all_methods().iter().map(|m| m.name).collect();
        let areas: BTreeSet<&str> = names.iter().map(|n| n.split_once('.').unwrap().0).collect();
        for m in CATALOG {
            for a in m.areas {
                assert!(areas.contains(a), "module {}: area `{a}` has no method", m.id);
            }
            for meth in m.methods {
                assert!(names.contains(meth), "module {}: method `{meth}` has no handler", m.id);
            }
        }
        for a in CORE_AREAS {
            assert!(areas.contains(a), "core area `{a}` has no method");
        }
        let linked: BTreeSet<&str> = builtin_modules().iter().map(|m| m.id()).collect();
        let order: Vec<&str> = CATALOG.iter().map(|s| s.id).filter(|id| linked.contains(id)).collect();
        let ids: Vec<&str> = builtin_modules().iter().map(|m| m.id()).collect();
        assert_eq!(ids, order, "builtin_modules() follows the catalogue order");
    }

    #[test]
    fn module_policies_follow_the_plan() {
        registered();
        let mut computer = 0;
        for m in all_methods().iter().filter(|m| m.name.starts_with("computer.")) {
            let p = policy_for(m.name).unwrap();
            assert!(p.local_only, "{} must be local-only", m.name);
            computer += 1;
        }
        assert!(computer >= 30, "computer.* incl. cursor mode: {computer}");
        let jarvis = all_methods().iter().filter(|m| m.name.starts_with("jarvis.")).count();
        assert_eq!(jarvis, 8);
        for m in all_methods().iter().filter(|m| m.name.starts_with("jarvis.")) {
            assert!(policy_for(m.name).unwrap().local_only, "{}", m.name);
        }
        for m in ["voice.setEngineKey", "voice.downloadModel", "voice.removeModel", "voice.bargeStart"] {
            assert!(policy_for(m).unwrap().local_only, "{m}");
        }
        for m in ["voice.transcribe", "voice.synthesize", "voice.phrase"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Expensive, "{m}");
        }
        assert!(!policy_for("voice.getConfig").unwrap().local_only);
    }

    #[test]
    fn phase7_methods_follow_the_plan() {
        // (moved from `orkestr-protocol`: the policies live in the module crates)
        registered();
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
    fn engine_and_editor_policies_follow_the_plan() {
        // (moved from `orkestr-protocol`: the policies live in the module crates)
        registered();
        // Codex follows the Claude Code panel
        for m in ["codex.install", "codex.login", "codex.logout", "codex.openInTerminal", "engines.setConfig"] {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        for m in ["codex.send", "codex.start", "codex.compact", "claudeCode.send", "claudeCode.start"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Expensive, "{m}");
        }
        for m in ["codex.interrupt", "codex.stop", "claudeCode.interrupt", "claudeCode.stop"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Emergency, "{m}");
        }
        for m in ["codex.status", "codex.limits", "codex.models", "codex.threads", "engines.status"] {
            assert_eq!(policy_for(m).unwrap().min_role, Role::Viewer, "{m}");
        }
        for m in ["codex.limits", "codex.models", "codex.threads", "codex.transcript"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Read, "{m}");
        }
        assert_eq!(policy_for("codex.respondApproval").unwrap().min_role, Role::Operator);
        for m in ["claudeCode.loginInTerminal", "claudeCode.setBinaryPath", "claudeCode.openInTerminal"] {
            assert!(policy_for(m).unwrap().local_only, "{m} must be local-only");
        }
        // host processes / host-wide installs: whole areas local-only
        for area in ["vscode.", "extensions.", "lsp.", "claudeEngine."] {
            let methods: Vec<_> = all_methods().into_iter().filter(|m| m.name.starts_with(area)).collect();
            assert!(!methods.is_empty(), "{area}");
            for m in methods {
                assert!(policy_for(m.name).unwrap().local_only, "{} must be local-only", m.name);
            }
        }
        assert_eq!(policy_for("architecture.refresh").unwrap().rate_class, RateClass::Expensive);
        assert_eq!(policy_for("architecture.map").unwrap().rate_class, RateClass::Read);
        for m in ["benchmarks.models", "benchmarks.agents", "benchmarks.records"] {
            assert_eq!(policy_for(m).unwrap().rate_class, RateClass::Read, "{m}");
        }
    }

    /// Writes `methods.ts` (core + module methods) to the ts-rs export dir;
    /// `npm run gen:protocol` runs it after `orkestr-protocol`'s export.
    #[test]
    fn export_bindings() {
        let cfg = ts_rs::Config::from_env();
        orkestr_protocol::export::write_methods_ts(&cfg, &all_methods());
    }
}
