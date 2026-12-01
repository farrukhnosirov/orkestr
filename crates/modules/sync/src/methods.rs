//! Method table of the sync module: every `sync.*` method with its access
//! policy. The markers and wire types stay in `orkestr_protocol::methods::sync`
//! (exported to `packages/protocol/src/generated` under unchanged names); the
//! module owns the routing and the policies.

use orkestr_protocol::methods::sync as m;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};

/// Every `sync.*` method with its policy.
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<m::Configure>(MethodPolicy::local()),
        ModuleMethod::of::<m::Status>(verb_default("sync.status")),
        ModuleMethod::of::<m::Now>(MethodPolicy::write()),
        ModuleMethod::of::<m::ContinueOn>(MethodPolicy::write()),
        ModuleMethod::of::<m::Resume>(verb_default("sync.resume")),
        ModuleMethod::of::<m::ListConflicts>(verb_default("sync.listConflicts")),
        ModuleMethod::of::<m::ResolveConflict>(MethodPolicy::write()),
        ModuleMethod::of::<m::RotateKeys>(MethodPolicy::local()),
    ]
}

#[cfg(test)]
mod tests {
    use orkestr_protocol::policy::Role;

    use super::*;

    fn policy(name: &str) -> MethodPolicy {
        all().into_iter().find(|m| m.name() == name).map(|m| m.policy).unwrap_or_else(|| panic!("{name}"))
    }

    #[test]
    fn sync_methods_follow_the_plan() {
        for m in ["sync.configure", "sync.rotateKeys"] {
            assert!(policy(m).local_only, "{m} must be local-only");
        }
        for m in ["sync.status", "sync.resume", "sync.listConflicts"] {
            let p = policy(m);
            assert_eq!(p.min_role, Role::Viewer, "{m}");
            assert!(!p.local_only, "{m}");
        }
        for m in ["sync.now", "sync.continueOn", "sync.resolveConflict"] {
            assert_eq!(policy(m).min_role, Role::Operator, "{m}");
        }
    }
}
