//! # orkestr-mod-benchmarks
//!
//! Built-in module `benchmarks` (catalogue area `benchmarks`; Orkestr 2.0
//! stage 3): benchmark collection from the event log (§22, §68.38–39), the
//! model benchmark / agent performance tables (`benchmarks.*`) and the
//! historical statistics the provider registry's auto router blends into its
//! scores, on top of the core module API ([`orkestr_core::Module`]).
//!
//! * The [`BenchmarkStats`] exist only while the module runs: [`BenchmarksModule`]
//!   creates them in `start`, wires them into the router and spawns the
//!   collector; `stop` unwires them (the router scores without history).
//! * The data itself (execution records, usage) lives in the cost engine
//!   (core); the tables of `benchmarks.*` read it on demand.
//! * Context-index invalidation on `FileChanged` used to run in the
//!   collector; it is core work now (`orkestr_core::context_index`).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod rpc;
pub mod stats;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_protocol::policy::ModuleMethod;

pub use stats::{history_of, routing_score, BenchmarkStats};

/// Catalogue id.
pub const ID: &str = "benchmarks";

/// The `benchmarks` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct BenchmarksModule;

impl BenchmarksModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for BenchmarksModule {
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
        let stats = Arc::new(BenchmarkStats::new());
        ctx.provide(Arc::clone(&stats));
        stats::spawn_collector(Arc::clone(ctx.services()), stats, ctx.token().clone());
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.services().providers.clear_stats_source();
        ctx.withdraw::<BenchmarkStats>();
        ModuleStop::Clean
    }
}
