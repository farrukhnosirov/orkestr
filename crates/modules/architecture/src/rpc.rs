//! `architecture.*` handlers (§21, §68.48). Thin layer over
//! [`orkestr_insight::ArchitectureService`]: the project root is resolved
//! here, scanning / snapshots / diffs live in the insight crate.

use std::sync::Arc;

use orkestr_core::module_api::require_service;
use orkestr_core::rpc::replay::insight_to_rpc;
use orkestr_core::rpc::vcs::project_root;
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_insight::ArchitectureService;
use orkestr_protocol::RpcError;

use crate::methods::{
    self as a, ArchDiffParams, ArchDiffResult, ArchMapParams, ArchMapResult, ArchRefreshParams, ArchRefreshResult,
};

fn arch(ctx: &RpcContext) -> Result<Arc<ArchitectureService>, RpcError> {
    require_service::<ArchitectureService>(&ctx.services, crate::ID)
}

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<a::Map, _, _>(|ctx: RpcContext, p: ArchMapParams| async move {
            let svc = arch(&ctx)?;
            let map = match svc.get(p.project_id, p.snapshot_id.as_deref()).await.map_err(insight_to_rpc)? {
                Some(map) => map,
                None => {
                    // First open: scan once (later refreshes are incremental / automatic).
                    let root = project_root(&ctx, p.project_id).await?;
                    svc.refresh(p.project_id, root, false, false).await.map_err(insight_to_rpc)?.map
                }
            };
            let snapshots = svc.snapshots(p.project_id).await.map_err(insight_to_rpc)?;
            Ok(ArchMapResult { map, snapshots })
        })
        .method::<a::Refresh, _, _>(|ctx: RpcContext, p: ArchRefreshParams| async move {
            let root = project_root(&ctx, p.project_id).await?;
            let out = arch(&ctx)?
                .refresh(p.project_id, root, p.full.unwrap_or(false), false)
                .await
                .map_err(insight_to_rpc)?;
            Ok(ArchRefreshResult { map: out.map, changed: out.changed, diff: out.diff })
        })
        .method::<a::Diff, _, _>(|ctx: RpcContext, p: ArchDiffParams| async move {
            let diff =
                arch(&ctx)?.diff(p.project_id, p.from.as_deref(), p.to.as_deref()).await.map_err(insight_to_rpc)?;
            Ok(ArchDiffResult { diff })
        });
}
