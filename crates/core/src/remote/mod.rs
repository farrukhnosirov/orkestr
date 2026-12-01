//! Remote callers in the core (Phase 4, ADR-0030; Orkestr 2.0 stage 3).
//!
//! The remote-access engine — gateway tunnel, E2E sessions, device registry,
//! pairing, Web Push — is the `remote` module crate (`orkestr-mod-remote` over
//! the engine crate `orkestr-remote`). The core keeps what every remote call
//! passes through, whichever module serves it:
//!
//! * [`authz`] — `MethodPolicy` enforcement for `Principal::Remote` (role,
//!   local-only, project scope, remote terminal, rate limit, step-up), the
//!   topic / event filters of remote subscriptions;
//! * [`audit_call`] — the audit record of every remote decision;
//! * [`SessionRunner`] — the connection logic the tunnel runs per stream.
//!
//! The rate limits and step-up challenges live with the device registry in
//! the module, behind [`RemoteGate`] (published as [`RemoteAccess`] in the
//! module service map while the module runs). Without it every remote call is
//! refused (fail closed); with the module off there is no tunnel either.

pub mod authz;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use orkestr_domain::{Actor, AuditOutcome, DeviceId};
use orkestr_protocol::policy::RateClass;
use orkestr_protocol::RpcError;
use orkestr_security::audit::NewAudit;
use tokio::sync::mpsc;

use crate::rpc::RemotePrincipal;
use crate::services::Services;

/// Runs one RPC session over text channels (decrypted frames in, frames out)
/// for a remote principal — the same connection logic as the local WS. The
/// core builds it; the `remote` module hands it to its tunnel
/// ([`crate::ModuleCtx::remote_session_runner`]).
pub type SessionRunner = Arc<
    dyn Fn(RemotePrincipal, mpsc::Receiver<String>, mpsc::Sender<String>) -> Pin<Box<dyn Future<Output = ()> + Send>>
        + Send
        + Sync,
>;

/// What the authorization of remote calls needs from the device registry of
/// the `remote` module.
pub trait RemoteGate: Send + Sync {
    /// Takes one token of `device`'s bucket for `class`; `Err(retry_after)`
    /// when it is empty.
    ///
    /// # Errors
    /// The bucket is empty.
    fn check_rate(&self, device: DeviceId, class: RateClass) -> Result<(), Duration>;

    /// Issues a single-use step-up challenge bound to device + method + params.
    fn issue_step_up(&self, device: DeviceId, method: &str, params_hash: &[u8; 32]) -> String;

    /// Verifies (and consumes) a step-up assertion.
    ///
    /// # Errors
    /// The reason the assertion was refused.
    fn verify_step_up(
        &self,
        device: DeviceId,
        method: &str,
        params_hash: &[u8; 32],
        assertion: &serde_json::Value,
    ) -> Result<(), String>;
}

/// The [`RemoteGate`] of the running `remote` module (module service map).
pub struct RemoteAccess(pub Arc<dyn RemoteGate>);

impl std::fmt::Debug for RemoteAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteAccess").finish_non_exhaustive()
    }
}

/// The gate of the running `remote` module, if any.
#[must_use]
pub fn gate(services: &Services) -> Option<Arc<dyn RemoteGate>> {
    services.module_service::<RemoteAccess>().map(|a| Arc::clone(&a.0))
}

/// Records the decision on a remote RPC call (method, params hash, decision).
pub async fn audit_call(
    services: &Services,
    device: DeviceId,
    method: &str,
    params: &serde_json::Value,
    denied: Option<&RpcError>,
) {
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(authz::params_hash(params));
    let (outcome, decision) = match denied {
        None => (AuditOutcome::Allowed, "allowed".to_owned()),
        Some(e) => (AuditOutcome::Denied, e.code.as_str().to_owned()),
    };
    let mut entry = NewAudit::new(Actor::RemoteDevice(device), "remote.call", method.to_owned(), outcome);
    entry.details = serde_json::json!({ "method": method, "paramsHash": hash, "decision": decision });
    services.security.audit.record(entry).await;
}
