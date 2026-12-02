//! # orkestr-mod-sync
//!
//! Built-in module `sync` (catalogue area `sync`, requires `remote`; Orkestr
//! 2.0 stage 3): encrypted project sync and Seamless Continue (Phase 4,
//! ADR-0031) on top of the core module API ([`orkestr_core::Module`]).
//!
//! * The sync engine (`<data_dir>/sync`, SQLite) is opened only while the
//!   module runs: [`SyncModule`] opens it in `start` (with the offline-queue
//!   retry loop) and drops it in `stop`.
//! * Gateway credentials for `sync.configure` come from the remote-access
//!   service the `remote` module publishes (found by type, no crate
//!   dependency on the remote module).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod rpc;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_protocol::policy::ModuleMethod;
use orkestr_sync::{DefaultSyncEngine, SyncEngine};

/// Catalogue id.
pub const ID: &str = "sync";

/// How often the offline queue retries pending uploads / failed rounds.
const RETRY_EVERY: Duration = Duration::from_secs(30);

/// The engine the handlers use (published while the module runs).
pub struct SyncHandle(pub Arc<dyn SyncEngine>);

impl std::fmt::Debug for SyncHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncHandle").finish_non_exhaustive()
    }
}

/// The `sync` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct SyncModule;

impl SyncModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for SyncModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let dir = ctx.paths().data_dir.join("sync");
        let engine = tokio::task::spawn_blocking(move || DefaultSyncEngine::open(&dir))
            .await
            .map_err(|e| format!("sync engine: {e}"))?
            .map_err(|e| format!("sync engine unavailable: {e}"))?;
        // Offline queue (§8): retry pending uploads / failed rounds.
        let retry = engine.clone();
        ctx.spawn(async move { retry.run_retry_loop(RETRY_EVERY).await });
        ctx.provide(Arc::new(SyncHandle(Arc::new(engine))));
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<SyncHandle>();
        ModuleStop::Clean
    }
}
