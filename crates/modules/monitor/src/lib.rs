//! # orkestr-mod-monitor
//!
//! Built-in module `monitor` (catalogue area `monitor`; Orkestr 2.0 stage 3):
//! the infrastructure monitor of `orkestr-monitor` (ADR-0042) on top of the
//! core module API ([`orkestr_core::Module`]).
//!
//! * The [`MonitorService`] exists only while the module runs: `start`
//!   creates it, connects its feeds (node snapshots of the `cluster` module's
//!   directory through the core, deployment logs of the `deploy` module — looked up on every poll, so
//!   the order in which the modules start does not matter) and spawns its
//!   loops; `stop` cancels the loops and drops it. Enabling the module again
//!   creates a fresh service (no restart needed).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::{Arc, Weak};

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_deploy::DeployService;
use orkestr_domain::{DeploymentId, Node};
use orkestr_monitor::{DeploymentLogFeed, DeploymentRef, MonitorService, NodeMetricsSource};
use orkestr_protocol::methods::deploy::DeployLogsResult;
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "monitor";

/// The `monitor` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct MonitorModule;

impl MonitorModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

/// Remote node metrics for the monitor: every node the core knows
/// ([`orkestr_core::nodes::snapshots`]: the `cluster` module's directory while
/// it runs, else this node alone).
struct HubNodes(Weak<Services>);

#[async_trait]
impl NodeMetricsSource for HubNodes {
    async fn nodes(&self) -> Vec<Node> {
        let Some(s) = self.0.upgrade() else { return Vec::new() };
        match orkestr_core::nodes::snapshots(&s).await {
            Ok(snaps) => snaps.into_iter().map(|n| n.node).collect(),
            Err(e) => {
                tracing::debug!(error = %e, "node snapshots unavailable for the monitor");
                Vec::new()
            }
        }
    }
}

/// Deployment logs for the monitor (`deploy:<id>` log sources), read from
/// the `deploy` module's service while that module runs.
struct DeployFeed(Weak<Services>);

impl DeployFeed {
    fn deploy(&self) -> Option<Arc<DeployService>> {
        self.0.upgrade().and_then(|s| s.module_service::<DeployService>())
    }
}

#[async_trait]
impl DeploymentLogFeed for DeployFeed {
    async fn recent(&self, limit: usize) -> Vec<DeploymentRef> {
        let Some(deploy) = self.deploy() else { return Vec::new() };
        let limit = u32::try_from(limit).unwrap_or(u32::MAX);
        match deploy.recent(limit).await {
            Ok(refs) => refs
                .into_iter()
                .map(|r| DeploymentRef {
                    deployment_id: r.deployment_id,
                    project_id: Some(r.project_id),
                    name: r.name,
                    finished_at: r.finished_at,
                })
                .collect(),
            Err(e) => {
                tracing::debug!(error = %e, "recent deployments unavailable for the monitor");
                Vec::new()
            }
        }
    }

    async fn read(&self, deployment_id: DeploymentId, offset: u64) -> Result<DeployLogsResult, String> {
        let deploy = self.deploy().ok_or_else(|| "the deploy module is not running".to_owned())?;
        deploy.logs(deployment_id, offset).await.map_err(|e| e.to_string())
    }
}

#[async_trait]
impl Module for MonitorModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::monitor::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        orkestr_monitor::monitor_migrations()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let monitor = MonitorService::new(orkestr_monitor::MonitorDeps {
            db: ctx.db().clone(),
            events: ctx.events().clone(),
            nodes: Arc::clone(&ctx.services().nodes),
            data_dir: ctx.paths().data_dir.join("monitor"),
        });
        monitor.set_node_source(Arc::new(HubNodes(ctx.weak_services())));
        monitor.set_deployment_logs(Arc::new(DeployFeed(ctx.weak_services())));
        monitor.start().await.map_err(|e| e.to_string())?;
        ctx.provide(Arc::new(monitor));
        // alert worker, sampler, check scheduler, deployment log poller
        Ok(4)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        if let Some(monitor) = ctx.withdraw::<MonitorService>() {
            monitor.shutdown();
        }
        ModuleStop::Clean
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(monitor) = ctx.service::<MonitorService>() {
            monitor.shutdown();
        }
    }
}
