//! # orkestr-mod-deploy
//!
//! Built-in module `deploy` (catalogue areas `deploy`, `environments`;
//! Orkestr 2.0 stage 3): environments and deployments of `orkestr-deploy`
//! (ADR-0041) on top of the core module API ([`orkestr_core::Module`]).
//!
//! * The [`DeployService`] exists only while the module runs: `start` creates
//!   it and publishes it in the service map (the `monitor` module reads
//!   deployment logs through it, the `plugins` module registers plugin
//!   deployment providers on it); `stop` kills the locally deployed process
//!   trees and drops it.
//! * *Stop All AI* cancels every running deployment.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_deploy::DeployService;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "deploy";

/// The `deploy` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct DeployModule;

impl DeployModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for DeployModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::deploy::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        orkestr_deploy::deploy_migrations()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let deploy = DeployService::new(orkestr_deploy::DeployDeps {
            db: ctx.db().clone(),
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            objects: Arc::clone(&ctx.services().objects),
            data_dir: ctx.paths().data_dir.join("deploy"),
        });
        ctx.provide(Arc::new(deploy));
        Ok(0)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        // Locally deployed processes: kill their trees, never orphan them.
        if let Some(deploy) = ctx.withdraw::<DeployService>() {
            deploy.shutdown().await;
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        match services.module_service::<DeployService>() {
            Some(deploy) => deploy.cancel_all().await,
            None => 0,
        }
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(deploy) = ctx.service::<DeployService>() {
            deploy.shutdown().await;
        }
    }
}
