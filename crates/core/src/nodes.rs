//! Nodes in the core (Orkestr 2.0 stage 3).
//!
//! The local node (hardware, resources, power: [`orkestr_node::NodeMonitor`],
//! `nodes.list|info|resources|power`) is part of the core. The multi-node
//! coordinator / worker (Phase 6: enrolled workers, links, heartbeats, jobs,
//! model distribution) is the `cluster` module crate (`orkestr-mod-cluster`);
//! while it runs it publishes a [`NodeDirectory`] in the module service map and
//! `nodes.list` (and the monitor) list every enrolled node through it;
//! otherwise only this node is listed.

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_domain::TrustLevel;
use orkestr_node::profile::{apply_profile, load_profile, profile_labels, EnvSource};
use orkestr_node::NodeError;
use orkestr_protocol::methods::nodes::{NodeSlots, NodeSnapshot};
use orkestr_protocol::RpcError;

use crate::services::Services;

/// Every node this core knows (local first) — the `cluster` module's view.
#[async_trait]
pub trait NodeDirectory: Send + Sync {
    /// Snapshots of every node, this one first.
    ///
    /// # Errors
    /// Registry failure.
    async fn snapshots(&self) -> Result<Vec<NodeSnapshot>, NodeError>;
}

/// The [`NodeDirectory`] of the running `cluster` module (module service map).
pub struct Nodes(pub Arc<dyn NodeDirectory>);

impl std::fmt::Debug for Nodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Nodes").finish_non_exhaustive()
    }
}

/// Every node: the `cluster` module's directory while it runs, else this
/// node alone.
///
/// # Errors
/// Registry failure of the cluster module.
pub async fn snapshots(services: &Services) -> Result<Vec<NodeSnapshot>, NodeError> {
    match services.module_service::<Nodes>() {
        Some(dir) => dir.0.snapshots().await,
        None => Ok(vec![local_snapshot(services)]),
    }
}

/// This node as a snapshot without the cluster module (profile applied; no
/// jobs run here without it, so no slot is in use).
#[must_use]
pub fn local_snapshot(services: &Services) -> NodeSnapshot {
    let profile = load_profile(&EnvSource::process());
    let node = services.nodes.local_node();
    let node = match &profile {
        Some(p) => apply_profile(node, p),
        None => node,
    };
    let max = profile
        .as_ref()
        .and_then(|p| p.max_concurrent_jobs)
        .unwrap_or_else(|| (node.resources.cpu_cores / 4).clamp(1, 4));
    NodeSnapshot {
        status: node.status,
        last_heartbeat_at: node.last_heartbeat_at,
        node,
        trust_level: TrustLevel::Trusted,
        allowed_projects: vec!["*".into()],
        slots: NodeSlots { max, used: 0 },
        leases: Vec::new(),
        is_coordinator: true,
        labels: profile_labels(profile.as_ref()),
        model_digests: crate::rpc::models::installed_digests(services),
    }
}

/// Maps a node error onto an RPC error for UI methods.
#[must_use]
pub fn rpc_error(e: NodeError) -> RpcError {
    match e {
        NodeError::NotFound(id) => RpcError::not_found(format!("node {id} not found")),
        NodeError::Revoked(id) => RpcError::conflict(format!("node {id} is revoked")),
        NodeError::Rpc(r) => r,
        NodeError::Unimplemented(f) => RpcError::unimplemented_feature(f),
        other => RpcError::internal(other.to_string()),
    }
}
