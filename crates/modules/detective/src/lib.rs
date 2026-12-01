//! # orkestr-mod-detective
//!
//! Built-in module `detective` (catalogue area `detective`; Orkestr 2.0
//! stage 3): the Bug Detective of `orkestr-detective` (ADR-0042) on top of the
//! core module API ([`orkestr_core::Module`]).
//!
//! * The [`Detective`] exists only while the module runs: `start` creates it
//!   and installs its ports (recovers interrupted incidents, starts the
//!   `AlertRaised` listener); `stop` stops its background work and drops it.
//!   Enabling the module again creates a fresh service (no restart needed).
//! * Monitor and deployment data are read through the `monitor.*` /
//!   `deploy.*` RPC methods over the boot router (core + every linked module):
//!   the detective works without those modules.
//! * *Stop All AI* cancels every running investigation.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_detective::Detective;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "detective";

/// The `detective` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct DetectiveModule;

impl DetectiveModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for DetectiveModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::detective::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        orkestr_detective::detective_migrations()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let router = ctx.router().ok_or("the core has not booted yet")?;
        let detective = Detective::new(orkestr_detective::DetectiveDeps {
            db: ctx.db().clone(),
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            data_dir: ctx.paths().data_dir.join("detective"),
        });
        rpc::detective::install(&detective, ctx.services(), router).await;
        ctx.provide(Arc::new(detective));
        // the `AlertRaised` listener
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        // Runs become resumable / failed (recovered by the next start).
        if let Some(detective) = ctx.withdraw::<Detective>() {
            detective.shutdown().await;
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        match services.module_service::<Detective>() {
            Some(detective) => detective.cancel_all().await,
            None => 0,
        }
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(detective) = ctx.service::<Detective>() {
            detective.shutdown().await;
        }
    }
}
