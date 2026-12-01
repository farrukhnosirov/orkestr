//! # orkestr-mod-plugins
//!
//! Built-in module `plugins` (catalogue areas `plugins`, `widgets`; Orkestr
//! 2.0 stage 3): the wasm plugin host of `orkestr-plugins` (ADR-0034) and the
//! widget catalogue RPC on top of the core module API ([`orkestr_core::Module`]).
//!
//! * The [`PluginService`] exists only while the module runs: `start` creates
//!   it and wires it ([`plugin_tools::wire`]: agent tools, `RpcRead` host
//!   calls over the boot router, persisted state, event delivery, plugin
//!   deployment providers on the `deploy` module's service) and publishes the
//!   plugin widget source of the core catalogue ([`orkestr_core::widgets`]).
//! * `stop` interrupts every running plugin call (the plugins keep their
//!   enabled / disabled state — unlike the kill switch), removes the plugin tools from
//!   the agent runtime and the deployment adapters from the deploy service on
//!   the fly, and drops the service; enabling the module again creates a
//!   fresh one (no restart needed).
//! * When the `deploy` module (re)starts while this one runs, the plugin
//!   deployment providers move to its new service ([`Module::on_module_started`]).
//! * The publisher trust store is the core's (`orkestr-trust`): the plugin
//!   tables are created by the core's migration list, so the module has no
//!   migrations of its own.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod plugin_tools;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::widgets::PluginWidgets;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_deploy::DeployService;
use orkestr_plugins::PluginService;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "plugins";

/// The `plugins` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct PluginsModule;

impl PluginsModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for PluginsModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::plugins::register(router);
        rpc::widgets::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let router = ctx.router().ok_or("the core has not booted yet")?;
        let plugins = Arc::new(PluginService::new(orkestr_plugins::PluginDeps {
            db: ctx.db().clone(),
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            data_dir: ctx.paths().data_dir.join("plugins"),
        }));
        plugin_tools::wire(ctx.services(), &plugins, router).await;
        ctx.provide(Arc::new(PluginWidgets(Arc::new(rpc::widgets::ServicePluginWidgets(Arc::clone(&plugins))))));
        ctx.provide(plugins);
        // event delivery
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<PluginWidgets>();
        if let Some(plugins) = ctx.withdraw::<PluginService>() {
            // running calls stop; the plugins keep their state for the next start
            plugins.stop_calls();
            plugin_tools::unwire(ctx.services(), &plugins);
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        match services.module_service::<PluginService>() {
            Some(plugins) => plugins.kill(None, "emergency stop").await.calls_interrupted as usize,
            None => 0,
        }
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(plugins) = ctx.service::<PluginService>() {
            plugins.stop_calls();
        }
    }

    async fn on_module_started(&self, ctx: &ModuleCtx, other: &'static str) {
        if other == "deploy" {
            if let (Some(plugins), Some(deploy)) = (ctx.service::<PluginService>(), ctx.service::<DeployService>()) {
                plugin_tools::attach_deploy(&plugins, &deploy).await;
            }
        }
    }
}
