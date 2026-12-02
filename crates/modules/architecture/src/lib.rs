//! # orkestr-mod-architecture
//!
//! Built-in module `architecture` (catalogue area `architecture`; Orkestr 2.0
//! stage 3): the Architecture Map of `orkestr-insight` (§21, §68.48) behind
//! `architecture.*`, on top of the core module API ([`orkestr_core::Module`]).
//!
//! * The [`ArchitectureService`] exists only while the module runs:
//!   [`ArchitectureModule`] creates it in `start` together with the debounced
//!   auto-refresh after file changes, and drops it in `stop`.
//! * `orkestr-insight` stays a dependency of the core: execution replay
//!   (`replay.*`, core) lives in the same crate, and its migrations (the
//!   architecture snapshot tables included) stay in the core's list.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_insight::ArchitectureService;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "architecture";

/// The `architecture` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct ArchitectureModule;

impl ArchitectureModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for ArchitectureModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::methods()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let svc = ArchitectureService::new(
            ctx.db().clone(),
            Some(ctx.events().clone()),
            orkestr_insight::ScanOptions::default(),
        );
        // Debounced incremental refresh after file changes (§21).
        orkestr_insight::arch::spawn_auto_refresh(
            svc.clone(),
            ctx.events().clone(),
            Arc::clone(&ctx.services().projects),
            orkestr_insight::arch::AutoRefreshConfig::default(),
            ctx.token().clone(),
        );
        ctx.provide(Arc::new(svc));
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<ArchitectureService>();
        ModuleStop::Clean
    }
}
