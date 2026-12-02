//! # orkestr-mod-cluster
//!
//! Built-in module `cluster` (catalogue areas `node`, `jobs` and the methods
//! `nodes.enroll|revoke|drain|setPolicy`, `models.distribute`; requires
//! `remote`; Orkestr 2.0 stage 3): the multi-node coordinator and worker of
//! Phase 6 (ADR-0039) on top of the core module API ([`orkestr_core::Module`]).
//!
//! * [`nodes::NodeHub`] — registry, links, enrollment, worker state — exists
//!   only while the module runs; `start` builds it over the core identity key
//!   of the `remote` module (found by type), wires the work packages
//!   ([`nodes::wiring::wire`]) and starts the heartbeat loop.
//! * The core keeps the local node (`NodeMonitor`, `nodes.list|info|
//!   resources|power`) and the local model store (`models.list|import`); the
//!   hub is published to it as a [`orkestr_core::nodes::NodeDirectory`] so
//!   `nodes.list` and the monitor see every enrolled node.
//! * The wiring is one-shot per process (per-core registries of the worker
//!   host / coordinator): re-enabling after a stop needs a restart
//!   (`restartable() = false`, stop → `restartRequired`).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod methods;
pub mod nodes;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::nodes::{NodeDirectory, Nodes};
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_node::NodeError;
use orkestr_protocol::methods::nodes::NodeSnapshot;
use orkestr_protocol::policy::ModuleMethod;
use orkestr_protocol::RpcError;

pub(crate) use orkestr_core::services;
pub(crate) use orkestr_remote as remote;

use crate::nodes::NodeHub;
use crate::services::Services;

/// Catalogue id.
pub const ID: &str = "cluster";

/// The node hub of the running module (handlers).
///
/// # Errors
/// `conflict {module}` when the module is enabled but not running.
pub fn hub(services: &Services) -> Result<Arc<NodeHub>, RpcError> {
    orkestr_core::module_api::require_service::<NodeHub>(services, ID)
}

/// Accessors of the module's services for its background work (which only
/// runs while the module — and so the hub — exists).
pub(crate) trait ClusterServices {
    /// The node hub.
    fn node_hub(&self) -> Arc<NodeHub>;
    /// The remote-access engine of the `remote` module.
    fn remote(&self) -> Option<Arc<remote::RemoteService>>;
}

impl ClusterServices for Services {
    fn node_hub(&self) -> Arc<NodeHub> {
        // the hub is published before any background work starts and never
        // withdrawn while the process runs (the module is not restartable)
        self.module_service::<NodeHub>().expect("cluster module: node hub not running")
    }

    fn remote(&self) -> Option<Arc<remote::RemoteService>> {
        self.module_service::<remote::RemoteService>()
    }
}

/// The hub as the core's node directory.
struct Directory(Arc<NodeHub>);

#[async_trait]
impl NodeDirectory for Directory {
    async fn snapshots(&self) -> Result<Vec<NodeSnapshot>, NodeError> {
        self.0.snapshots().await
    }
}

/// The `cluster` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct ClusterModule;

impl ClusterModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for ClusterModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        // node registry + enrollments (WP-A)
        nodes::registry_store::NODE_MIGRATIONS.to_vec()
    }

    fn restartable(&self) -> bool {
        false
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let s = ctx.services();
        let remote =
            ctx.service::<remote::RemoteService>().ok_or("the `remote` module (core identity key) is not running")?;
        let router = ctx.router().ok_or("not booted")?;
        let hub =
            Arc::new(NodeHub::new(s.db.clone(), Arc::clone(&s.nodes), remote, &orkestr_node::EnvSource::process()));
        ctx.provide(Arc::clone(&hub));
        ctx.provide(Arc::new(Nodes(Arc::new(Directory(hub)))));
        // Multi-node (Phase 6): registry ↔ jobs ↔ blobs ↔ models, then
        // heartbeats to enrolled workers.
        nodes::wiring::wire(s, router, ctx.token());
        nodes::heartbeat::spawn(Arc::clone(s), ctx.token().clone());
        Ok(2)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        // The heartbeat loop and the coordinator's loops stop with the module
        // token; the one-shot wiring (and the hub it points at) stays until
        // the core restarts — re-enabling reports `restartRequired`.
        let _ = ctx;
        ModuleStop::Clean
    }
}
