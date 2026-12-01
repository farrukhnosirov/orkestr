//! # orkestr-mod-marketplace
//!
//! Built-in module `marketplace` (catalogue area `marketplace`, requires
//! `plugins`; Orkestr 2.0 stage 3): signed registries of agent templates,
//! plugins / widgets and external modules (`orkestr-marketplace`, ADR-0040) on
//! top of the core module API ([`orkestr_core::Module`]).
//!
//! * The [`Marketplace`] exists only while the module runs (`start` creates
//!   it, `stop` drops it).
//! * Installs go to the agent templates (core), the `plugins` module's host
//!   (found in the service map — never a crate dependency on that module) and
//!   the core's external module host; signer pinning uses the core's
//!   publisher trust store (`orkestr-trust`).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_marketplace::Marketplace;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "marketplace";

/// The `marketplace` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct MarketplaceModule;

impl MarketplaceModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for MarketplaceModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::marketplace::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        orkestr_marketplace::marketplace_migrations()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let marketplace = Marketplace::new(orkestr_marketplace::MarketplaceDeps {
            db: ctx.db().clone(),
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            data_dir: ctx.paths().data_dir.join("marketplace"),
        });
        ctx.provide(Arc::new(rpc::marketplace::SharedTrust(orkestr_trust::TrustStore::new(ctx.db().clone()))));
        ctx.provide(Arc::new(marketplace));
        Ok(0)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<Marketplace>();
        ctx.withdraw::<rpc::marketplace::SharedTrust>();
        ModuleStop::Clean
    }
}
