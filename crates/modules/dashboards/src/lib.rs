//! # orkestr-mod-dashboards
//!
//! Built-in module `dashboards` (catalogue area `dashboards`; Orkestr 2.0
//! stage 3): the Dashboard Builder (ADR-0034) — persisted dashboards
//! ([`store`]) validated against the widget catalogue of the core
//! ([`orkestr_core::widgets`]: built-ins plus the widgets of the `plugins`
//! module while it runs). Mission Control (`dashboard.*`) stays in the core.
//!
//! The module has no service or background work: its handlers open the store
//! over the core database per call; the module gate keeps them closed while
//! the module is off.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod rpc;
pub mod store;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx};
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "dashboards";

/// The `dashboards` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct DashboardsModule;

impl DashboardsModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for DashboardsModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::dashboards::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        store::DASHBOARD_MIGRATIONS.to_vec()
    }

    async fn start(&self, _ctx: &ModuleCtx) -> Result<u64, String> {
        Ok(0)
    }
}
