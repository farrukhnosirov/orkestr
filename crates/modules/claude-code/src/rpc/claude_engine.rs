//! `claudeEngine.*` handlers (logic in [`crate::engine`]).

use crate::methods::claude_engine::{
    self as m, ClaudeAgentsParams, ClaudeEngineStatusParams, DeleteClaudeAgentParams, SaveClaudeAgentParams,
    SetClaudeModelParams, UseClaudeForEverythingParams,
};
use orkestr_protocol::RpcError;

use orkestr_core::rpc::{RpcContext, RpcRouter};

use super::claude_code::claude;
use crate::engine;

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::Status, _, _>(|ctx: RpcContext, p: ClaudeEngineStatusParams| async move {
            Ok::<_, RpcError>(engine::status(&ctx.services, &*claude(&ctx)?, p.refresh).await)
        })
        .method::<m::UseForEverything, _, _>(|ctx: RpcContext, p: UseClaudeForEverythingParams| async move {
            engine::use_for_everything(&ctx.services, &*claude(&ctx)?, p.model).await
        })
        .method::<m::SetModel, _, _>(|ctx: RpcContext, p: SetClaudeModelParams| async move {
            engine::set_model(&ctx.services, &*claude(&ctx)?, p.model).await
        })
        .method::<m::Agents, _, _>(|ctx: RpcContext, p: ClaudeAgentsParams| async move {
            engine::agents(&ctx.services, &*claude(&ctx)?, p.project_id, p.refresh).await
        })
        .method::<m::SaveAgent, _, _>(|ctx: RpcContext, p: SaveClaudeAgentParams| async move {
            engine::save_agent(&ctx.services, p).await
        })
        .method::<m::DeleteAgent, _, _>(|ctx: RpcContext, p: DeleteClaudeAgentParams| async move {
            engine::delete_agent(&ctx.services, p).await
        });
}
