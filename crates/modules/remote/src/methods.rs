//! Method table of the remote module: `remote.*`, `devices.*` and `push.*`
//! with their access policies. The markers and the method types live in
//! `orkestr_remote::api` (`remote.*`, `devices.*`; the remote engine returns
//! them) and `crate::api` (`push.*`) since Orkestr 2.1; the tunnel frames,
//! `PushTransport`, `RemotePrincipal` and the event payloads stay in
//! `orkestr_protocol::methods::{remote, push}` (the gateway and the core
//! share them).

use crate::api as p;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod, RateClass, Role, StepUp};
use orkestr_remote::api as r;

/// Every method of the module with its policy.
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let subscribe = MethodPolicy::new(Role::Viewer, StepUp::Never, RateClass::Write);
    vec![
        // remote access (Phase 4)
        ModuleMethod::of::<r::Enable>(MethodPolicy::local()),
        ModuleMethod::of::<r::Disable>(MethodPolicy::emergency()),
        ModuleMethod::of::<r::Status>(verb_default("remote.status")),
        ModuleMethod::of::<r::RevokeAllSessions>(MethodPolicy::emergency()),
        ModuleMethod::of::<r::DevicesStartPairing>(MethodPolicy::local()),
        ModuleMethod::of::<r::DevicesApprove>(MethodPolicy::local()),
        ModuleMethod::of::<r::DevicesList>(verb_default("devices.list")),
        ModuleMethod::of::<r::DevicesRevoke>(MethodPolicy::admin_step_up()),
        ModuleMethod::of::<r::DevicesRegisterStepUp>(MethodPolicy::new(Role::Operator, StepUp::Never, RateClass::Auth)),
        // Web Push (Phase 4, ADR-0036)
        ModuleMethod::of::<p::VapidKey>(verb_default("push.vapidKey")),
        ModuleMethod::of::<p::Subscribe>(subscribe),
        ModuleMethod::of::<p::Unsubscribe>(subscribe),
        ModuleMethod::of::<p::Test>(MethodPolicy::write()),
        ModuleMethod::of::<p::RegisterNative>(subscribe),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(name: &str) -> MethodPolicy {
        all().into_iter().find(|m| m.name() == name).map(|m| m.policy).unwrap_or_else(|| panic!("{name}"))
    }

    #[test]
    fn phase4_methods_follow_the_plan() {
        for m in ["remote.enable", "devices.startPairing", "devices.approve"] {
            assert!(policy(m).local_only, "{m} must be local-only");
        }
        for m in ["remote.disable", "remote.revokeAllSessions"] {
            assert_eq!(policy(m).rate_class, RateClass::Emergency, "{m}");
            assert_eq!(policy(m).min_role, Role::Viewer, "{m}: stopping is allowed to every role");
        }
        for m in ["remote.status", "devices.list", "push.vapidKey"] {
            let p = policy(m);
            assert_eq!(p.min_role, Role::Viewer, "{m}");
            assert!(!p.local_only, "{m}");
        }
        for m in ["push.test", "devices.registerStepUp"] {
            assert_eq!(policy(m).min_role, Role::Operator, "{m}");
        }
        let native = policy("push.registerNative");
        assert_eq!(
            (native.min_role, native.step_up, native.rate_class),
            (Role::Viewer, StepUp::Never, RateClass::Write)
        );
        assert!(!native.local_only);
        let revoke = policy("devices.revoke");
        assert_eq!((revoke.min_role, revoke.step_up), (Role::Admin, StepUp::Always));
        assert!(all().iter().all(|m| !m.policy.coordinator_only));
    }
}
