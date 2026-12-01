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
    vec![orkestr_mod_computer::ComputerModule::linked(), orkestr_mod_voice::VoiceModule::linked()]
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
            assert_eq!(policy_for(m).unwrap().rate_class, orkestr_protocol::RateClass::Expensive, "{m}");
        }
        assert!(!policy_for("voice.getConfig").unwrap().local_only);
    }

    /// Writes `methods.ts` (core + module methods) to the ts-rs export dir;
    /// `npm run gen:protocol` runs it after `orkestr-protocol`'s export.
    #[test]
    fn export_bindings() {
        let cfg = ts_rs::Config::from_env();
        orkestr_protocol::export::write_methods_ts(&cfg, &all_methods());
    }
}
