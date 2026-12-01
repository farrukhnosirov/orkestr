//! Scoped module tokens.
//!
//! A backend process gets `ORKESTR_MODULE_TOKEN`: a random 256-bit token bound
//! to a [`ModuleGrant`] (module id + allowed RPC method patterns + event
//! kinds, derived from the manifest permissions the user accepted). Only the
//! sha256 of a token is kept in memory; tokens die with the process (a new one
//! is issued on every start) and never touch the disk.
//!
//! [`TokenRegistry::authorize`] is the check the core's RPC server runs for
//! every call on a module connection. A method passes only when **all** hold:
//!
//! 1. the token is live;
//! 2. the method is one of the module self-service methods
//!    ([`MODULE_SELF_METHODS`]), or
//! 3. its area is not in [`FORBIDDEN_AREAS`], the core knows the method
//!    (`orkestr_protocol::policy_for`; unknown → denied, fail closed), it is
//!    not local-only, coordinator-only, admin-only or step-up, and
//! 4. a granted pattern covers it: `rpcRead` patterns only cover Read-class
//!    methods (Viewer role, Read rate class), `rpcWrite` patterns any class.

use std::collections::HashMap;
use std::sync::Arc;

use orkestr_protocol::{policy_for, RateClass, Role, StepUp};
use parking_lot::RwLock;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::manifest::{method_matches, ModuleCapability, ModuleManifest, FORBIDDEN_AREAS};

/// Methods every module connection may call; the core handler scopes them to
/// the caller's own module id (reply to its UI, log, emit its own events).
pub const MODULE_SELF_METHODS: &[&str] =
    &["modules.respond", "modules.log", "modules.emit", "modules.status", "modules.statusItem"];

/// What a module token allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleGrant {
    /// Module id.
    pub module_id: String,
    /// Read-class method patterns.
    pub read: Vec<String>,
    /// Any-class method patterns.
    pub write: Vec<String>,
    /// Event kinds (`*` = all).
    pub events: Vec<String>,
    /// May show notifications.
    pub notifications: bool,
}

impl ModuleGrant {
    /// The grant of an installed module (its manifest permissions were accepted at install).
    #[must_use]
    pub fn from_manifest(m: &ModuleManifest) -> Self {
        let scopes = |cap: ModuleCapability| -> Vec<String> {
            m.permissions.iter().filter(|p| p.capability == cap).filter_map(|p| p.scope.clone()).collect()
        };
        Self {
            module_id: m.id.clone(),
            read: scopes(ModuleCapability::RpcRead),
            write: scopes(ModuleCapability::RpcWrite),
            events: scopes(ModuleCapability::Events),
            notifications: m.asks(ModuleCapability::Notifications),
        }
    }

    /// Whether `method` is allowed (see the module docs; no token check).
    ///
    /// # Errors
    /// Why it is refused.
    pub fn check_method(&self, method: &str) -> Result<(), Denial> {
        if MODULE_SELF_METHODS.contains(&method) {
            return Ok(());
        }
        let Some((area, verb)) = method.split_once('.') else { return Err(Denial::UnknownMethod) };
        if area.is_empty() || verb.is_empty() {
            return Err(Denial::UnknownMethod);
        }
        if FORBIDDEN_AREAS.contains(&area) {
            return Err(Denial::ForbiddenArea);
        }
        let Some(policy) = policy_for(method) else { return Err(Denial::UnknownMethod) };
        if policy.local_only
            || policy.coordinator_only
            || policy.min_role == Role::Admin
            || policy.step_up != StepUp::Never
        {
            return Err(Denial::Privileged);
        }
        let read_class = policy.min_role == Role::Viewer && policy.rate_class == RateClass::Read;
        let covered = self.write.iter().any(|p| method_matches(p, method))
            || (read_class && self.read.iter().any(|p| method_matches(p, method)));
        if covered {
            Ok(())
        } else {
            Err(Denial::NotGranted)
        }
    }

    /// Whether events of `kind` may be delivered to the module.
    #[must_use]
    pub fn allows_event(&self, kind: &str) -> bool {
        self.events.iter().any(|e| e == "*" || e == kind)
    }
}

/// Why a module call is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Denial {
    /// Unknown / revoked token.
    #[error("invalid or expired module token")]
    InvalidToken,
    /// Malformed or unknown method (fail closed).
    #[error("unknown method")]
    UnknownMethod,
    /// The area is never available to modules.
    #[error("this area is not available to modules")]
    ForbiddenArea,
    /// Local-only / admin / step-up / coordinator method.
    #[error("this method is not available to modules")]
    Privileged,
    /// Not covered by the module's permissions.
    #[error("the module has no permission for this method")]
    NotGranted,
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Live module tokens. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct TokenRegistry {
    inner: Arc<RwLock<HashMap<[u8; 32], Arc<ModuleGrant>>>>,
}

impl TokenRegistry {
    /// Empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Issues a new token for `grant`, revoking the module's previous tokens.
    #[must_use]
    pub fn issue(&self, grant: ModuleGrant) -> String {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let token = format!("okm_{}", hex::encode(raw));
        let mut map = self.inner.write();
        map.retain(|_, g| g.module_id != grant.module_id);
        map.insert(digest(&token), Arc::new(grant));
        token
    }

    /// Revokes every token of `module_id`.
    pub fn revoke(&self, module_id: &str) {
        self.inner.write().retain(|_, g| g.module_id != module_id);
    }

    /// The grant behind a live token.
    #[must_use]
    pub fn grant(&self, token: &str) -> Option<Arc<ModuleGrant>> {
        if !token.starts_with("okm_") {
            return None;
        }
        self.inner.read().get(&digest(token)).cloned()
    }

    /// Checks one RPC call of a module connection.
    ///
    /// # Errors
    /// [`Denial`].
    pub fn authorize(&self, token: &str, method: &str) -> Result<Arc<ModuleGrant>, Denial> {
        let grant = self.grant(token).ok_or(Denial::InvalidToken)?;
        grant.check_method(method)?;
        Ok(grant)
    }

    /// Checks delivery of an event kind to a module connection.
    ///
    /// # Errors
    /// [`Denial`].
    pub fn authorize_event(&self, token: &str, kind: &str) -> Result<Arc<ModuleGrant>, Denial> {
        let grant = self.grant(token).ok_or(Denial::InvalidToken)?;
        if grant.allows_event(kind) {
            Ok(grant)
        } else {
            Err(Denial::NotGranted)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> ModuleGrant {
        ModuleGrant {
            module_id: "acme.hello".into(),
            read: vec!["projects.list".into(), "tasks.*".into(), "vcs.discard".into()],
            write: vec!["layouts.*".into()],
            events: vec!["TaskCompleted".into()],
            notifications: false,
        }
    }

    #[test]
    fn authorize_checks_token_scope_and_class() {
        let reg = TokenRegistry::new();
        let token = reg.issue(grant());
        assert_eq!(reg.authorize(&token, "projects.list").unwrap().module_id, "acme.hello");
        assert!(reg.authorize(&token, "tasks.list").is_ok());
        // Not granted.
        assert_eq!(reg.authorize(&token, "projects.get").unwrap_err(), Denial::NotGranted);
        // Read grant never covers a write-class method (even if listed).
        assert_eq!(reg.authorize(&token, "vcs.discard").unwrap_err(), Denial::Privileged);
        assert_eq!(reg.authorize(&token, "tasks.create").unwrap_err(), Denial::NotGranted);
        // Forbidden areas, privileged and unknown methods.
        assert_eq!(reg.authorize(&token, "secrets.get").unwrap_err(), Denial::ForbiddenArea);
        assert_eq!(reg.authorize(&token, "modules.setEnabled").unwrap_err(), Denial::ForbiddenArea);
        assert_eq!(reg.authorize(&token, "settings.update").unwrap_err(), Denial::Privileged);
        assert_eq!(reg.authorize(&token, "projects.create").unwrap_err(), Denial::Privileged);
        assert_eq!(reg.authorize(&token, "nope").unwrap_err(), Denial::UnknownMethod);
        // Self-service methods are always allowed.
        assert!(reg.authorize(&token, "modules.respond").is_ok());
        // Events.
        assert!(reg.authorize_event(&token, "TaskCompleted").is_ok());
        assert_eq!(reg.authorize_event(&token, "AgentOutput").unwrap_err(), Denial::NotGranted);
        // Bad / revoked / replaced tokens.
        assert_eq!(reg.authorize("okm_00", "projects.list").unwrap_err(), Denial::InvalidToken);
        assert_eq!(reg.authorize("", "projects.list").unwrap_err(), Denial::InvalidToken);
        let second = reg.issue(grant());
        assert_eq!(reg.authorize(&token, "projects.list").unwrap_err(), Denial::InvalidToken);
        assert!(reg.authorize(&second, "projects.list").is_ok());
        reg.revoke("acme.hello");
        assert_eq!(reg.authorize(&second, "projects.list").unwrap_err(), Denial::InvalidToken);
    }

    #[test]
    fn grant_from_manifest() {
        let g = ModuleGrant::from_manifest(&crate::manifest::tests::sample());
        assert_eq!(g.read, vec!["projects.list".to_owned()]);
        assert!(g.write.is_empty() && g.allows_event("TaskCompleted") && !g.notifications);
    }
}
