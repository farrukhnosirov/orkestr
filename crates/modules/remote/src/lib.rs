//! # orkestr-mod-remote
//!
//! Built-in module `remote` (catalogue areas `remote`, `devices`, `push`;
//! Orkestr 2.0 stage 3): remote access through the self-hosted gateway
//! (Phase 4, ADR-0030) and Web Push (ADR-0036) on top of the core module API
//! ([`orkestr_core::Module`]).
//!
//! What lives where:
//!
//! * the engine — tunnel, E2E sessions, device registry, pairing, step-up,
//!   core identity key — is the crate `orkestr-remote`; this module runs it:
//!   `start` attaches it (re-dialing the tunnel when remote access is on),
//!   `stop` closes every session and the tunnel (the persisted switch stays);
//! * the core keeps the authorization of remote calls (`Principal::Remote`,
//!   `orkestr_core::remote::authz`) and their audit, and serves the decrypted
//!   streams with its own connection logic
//!   ([`orkestr_core::ModuleCtx::remote_session_runner`]); the module gives it
//!   the device registry's rate limits and step-up checks
//!   ([`orkestr_core::remote::RemoteAccess`]). Without the module the core
//!   refuses every remote call and no tunnel exists;
//! * `sync` (gateway credentials) and `cluster` (identity key, E2E client)
//!   find the [`RemoteService`] by type in the module service map.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod push;
pub mod rpc;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use orkestr_core::remote::{RemoteAccess, RemoteGate};
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_domain::DeviceId;
use orkestr_protocol::policy::{ModuleMethod, RateClass};
use orkestr_protocol::RpcError;
pub use orkestr_remote::RemoteService;

/// Catalogue id.
pub const ID: &str = "remote";

/// The remote-access service of the running module (handlers).
///
/// # Errors
/// `conflict {module}` when the module is enabled but not running.
pub fn remote_of(services: &Services) -> Result<Arc<RemoteService>, RpcError> {
    orkestr_core::module_api::require_service::<RemoteService>(services, ID)
}

/// The `remote` module.
#[derive(Debug, Default)]
pub struct RemoteModule {
    /// One engine per core: attached on the first start, suspended / resumed
    /// afterwards (its device registry and pairings survive a module restart,
    /// and the `cluster` module keeps a handle to it).
    service: OnceLock<Arc<RemoteService>>,
}

impl RemoteModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self::default())
    }
}

/// The core's view of the device registry ([`RemoteGate`]).
struct Gate(Arc<RemoteService>);

impl RemoteGate for Gate {
    fn check_rate(&self, device: DeviceId, class: RateClass) -> Result<(), Duration> {
        self.0.limiter().check(device, class)
    }

    fn issue_step_up(&self, device: DeviceId, method: &str, params_hash: &[u8; 32]) -> String {
        self.0.issue_step_up(device, method, params_hash)
    }

    fn verify_step_up(
        &self,
        device: DeviceId,
        method: &str,
        params_hash: &[u8; 32],
        assertion: &serde_json::Value,
    ) -> Result<(), String> {
        self.0.verify_step_up(device, method, params_hash, assertion)
    }
}

#[async_trait]
impl Module for RemoteModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::remote::register(router);
        rpc::push::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let service = match self.service.get() {
            Some(s) => {
                s.resume();
                Arc::clone(s)
            }
            None => {
                let runner = ctx.remote_session_runner().ok_or("not booted")?;
                let s = Arc::new(RemoteService::new());
                // Device registry + CIK; re-dials the tunnel when remote access is enabled.
                s.attach(
                    &ctx.paths().data_dir,
                    ctx.events().clone(),
                    Arc::clone(&ctx.security().audit),
                    runner,
                    ctx.core_token(),
                    ctx.services().version.clone(),
                )
                .map_err(|e| format!("cannot load the core identity key: {e}"))?;
                Arc::clone(self.service.get_or_init(|| s))
            }
        };
        ctx.provide(Arc::new(RemoteAccess(Arc::new(Gate(Arc::clone(&service))))));
        ctx.provide(service);
        // Web Push (ADR-0036): event → push loop.
        push::spawn_loop(ctx.services(), ctx.token().clone());
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<RemoteAccess>();
        if let Some(s) = ctx.withdraw::<RemoteService>() {
            // closes every session and the tunnel; the persisted switch stays
            s.suspend();
        }
        ModuleStop::Clean
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(s) = ctx.service::<RemoteService>() {
            s.suspend();
        }
    }
}
