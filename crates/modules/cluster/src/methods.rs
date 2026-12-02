//! Method table of the cluster module with the access policies. The `jobs.*`
//! markers and their params / results live in `crate::api::jobs` (Orkestr
//! 2.1); the `nodes.*` / `node.*` / `models.*` markers and the job / node
//! types shared with `orkestr-node`, `orkestr-task-engine` and the event
//! payloads stay in `orkestr_protocol::methods::{nodes, jobs, models}`
//! (`orkestr-node` calls the worker methods through them, `node.blob*`).

use crate::api::jobs as j;
use orkestr_protocol::methods::{models as md, nodes as n};
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};

/// Every method of the module with its policy.
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let worker = MethodPolicy::worker();
    vec![
        // coordinator view (UI)
        ModuleMethod::of::<n::Enroll>(MethodPolicy::admin_step_up()),
        ModuleMethod::of::<n::Revoke>(MethodPolicy::admin_step_up()),
        ModuleMethod::of::<n::Drain>(MethodPolicy::write()),
        ModuleMethod::of::<n::SetPolicy>(MethodPolicy::write()),
        // worker side of the node protocol (coordinator principals only)
        ModuleMethod::of::<n::Hello>(worker),
        ModuleMethod::of::<n::Heartbeat>(worker),
        // jobs (UI)
        ModuleMethod::of::<j::Submit>(MethodPolicy::write()),
        ModuleMethod::of::<j::List>(verb_default("jobs.list")),
        ModuleMethod::of::<j::Get>(verb_default("jobs.get")),
        ModuleMethod::of::<j::Migrate>(MethodPolicy::write()),
        ModuleMethod::of::<j::Cancel>(MethodPolicy::write()),
        // jobs (worker side)
        ModuleMethod::of::<j::Offer>(worker),
        ModuleMethod::of::<j::Drain>(worker),
        ModuleMethod::of::<j::JobCancel>(worker),
        // model distribution
        ModuleMethod::of::<md::Distribute>(MethodPolicy::expensive()),
        ModuleMethod::of::<md::BlobHas>(worker),
        ModuleMethod::of::<md::BlobPut>(worker),
        ModuleMethod::of::<md::BlobGet>(worker),
        ModuleMethod::of::<md::ModelInstall>(worker),
    ]
}

#[cfg(test)]
mod tests {
    use orkestr_protocol::policy::{RateClass, Role, StepUp};

    use super::*;

    fn policy(name: &str) -> MethodPolicy {
        all().into_iter().find(|m| m.name() == name).map(|m| m.policy).unwrap_or_else(|| panic!("{name}"))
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
            let p = policy(m);
            assert!(p.coordinator_only, "{m} must be coordinator-only");
            assert!(!p.local_only, "{m}");
            assert_eq!(p.rate_class, RateClass::Node, "{m}");
        }
        for m in ["nodes.enroll", "nodes.revoke"] {
            let p = policy(m);
            assert_eq!((p.min_role, p.step_up), (Role::Admin, StepUp::Always), "{m}");
        }
        for m in ["nodes.drain", "nodes.setPolicy", "jobs.submit", "jobs.migrate", "jobs.cancel", "models.distribute"] {
            let p = policy(m);
            assert_eq!(p.min_role, Role::Operator, "{m}");
            assert!(!p.coordinator_only && !p.local_only, "{m}");
        }
        for m in ["jobs.list", "jobs.get"] {
            assert_eq!(policy(m).min_role, Role::Viewer, "{m}");
        }
        // only the worker side is coordinator-only
        for m in all() {
            assert_eq!(m.policy.coordinator_only, worker.contains(&m.name()), "{}", m.name());
        }
    }
}
