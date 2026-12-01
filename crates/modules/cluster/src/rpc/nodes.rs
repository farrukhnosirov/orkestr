//! Coordinator view of the node registry (Phase 6): `nodes.enroll|revoke|
//! drain|setPolicy`. **Owner: WP-A.** (`nodes.list|info|resources|power` are
//! core methods; `nodes.list` lists the hub's nodes through the core's
//! `NodeDirectory` while this module runs.)

use orkestr_domain::Actor;
use orkestr_protocol::methods::nodes::{
    self as m, DrainNodeParams, EnrollNodeParams, NodeIdParams, NodeSnapshotResult, SetNodePolicyParams,
};
use orkestr_protocol::RpcError;

use super::{Principal, RpcContext, RpcRouter};
use crate::hub;

fn actor(ctx: &RpcContext) -> Actor {
    match &ctx.principal {
        Principal::Local | Principal::Module(_) => Actor::System,
        Principal::Remote(rp) => Actor::RemoteDevice(rp.device_id),
    }
}

/// Registers the coordinator methods.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::Enroll, _, _>(|ctx: RpcContext, p: EnrollNodeParams| async move {
            let a = actor(&ctx);
            hub(&ctx.services)?.enroll(&ctx.services, a, p).await
        })
        .method::<m::Revoke, _, _>(|ctx: RpcContext, p: NodeIdParams| async move {
            let node = hub(&ctx.services)?.mark_revoked(&ctx.services, p.node_id, "nodes.revoke").await?;
            Ok::<_, RpcError>(NodeSnapshotResult { node })
        })
        .method::<m::Drain, _, _>(|ctx: RpcContext, p: DrainNodeParams| async move {
            let node = hub(&ctx.services)?.set_draining(&ctx.services, p.node_id, p.drain).await?;
            Ok::<_, RpcError>(NodeSnapshotResult { node })
        })
        .method::<m::SetPolicy, _, _>(|ctx: RpcContext, p: SetNodePolicyParams| async move {
            let node = hub(&ctx.services)?.set_policy(p).await?;
            Ok::<_, RpcError>(NodeSnapshotResult { node })
        });
}
