//! `emergency.*` handlers (§52). Purely local: no provider/network calls.
//! (`emergency.lockVault` is registered by `rpc::secrets`.)

use orkestr_domain::Actor;
use orkestr_protocol::methods::emergency::{
    self as m, EmergencyFlagsView, EmergencyStatusResult, EmergencyStopResult, StopAgentParams, StopProjectParams,
    ToggleParams,
};
use orkestr_protocol::RpcError;
use orkestr_security::{EmergencyFlags, EmergencyOutcome};

use super::{RpcContext, RpcRouter};
use crate::error::security_to_rpc;
use crate::Services;

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::StopAll, _, _>(|ctx: RpcContext, _| async move { stop_all_as(&ctx.services, ctx.actor()).await })
        .method::<m::StopProject, _, _>(|ctx: RpcContext, p: StopProjectParams| async move {
            let sec = &ctx.services.security;
            let out = sec.stop_project(p.project_id, ctx.actor()).await.map_err(security_to_rpc)?;
            let terminals = ctx.services.terminals.stop_project_agents(p.project_id).await;
            let mut terminals = terminals + ctx.services.quality.cancel_project(p.project_id);
            if ctx.services.modules.is_active("claudeCode") {
                terminals += ctx.services.claude.manager.stop_project(p.project_id);
            }
            if ctx.services.modules.is_active("codex") {
                terminals += ctx.services.codex.stop_sessions(Some(p.project_id)).await;
            }
            Ok(stop_result(&ctx, out, terminals))
        })
        .method::<m::StopAgent, _, _>(|ctx: RpcContext, p: StopAgentParams| async move {
            let sec = &ctx.services.security;
            let out = sec.stop_agent(p.agent_id, ctx.actor()).await.map_err(security_to_rpc)?;
            let terminals = ctx.services.terminals.stop_agent(p.agent_id).await;
            Ok(stop_result(&ctx, out, terminals))
        })
        .method::<m::DisableFullAuto, _, _>(|ctx: RpcContext, p: ToggleParams| async move {
            let sec = &ctx.services.security;
            sec.disable_full_auto(p.disabled.unwrap_or(true), ctx.actor()).await.map_err(security_to_rpc)?;
            Ok(status(&ctx))
        })
        .method::<m::DisableNetworkTools, _, _>(|ctx: RpcContext, p: ToggleParams| async move {
            let sec = &ctx.services.security;
            sec.disable_network_tools(p.disabled.unwrap_or(true), ctx.actor()).await.map_err(security_to_rpc)?;
            Ok(status(&ctx))
        })
        .method::<m::Status, _, _>(|ctx: RpcContext, _| async move { Ok::<_, RpcError>(status(&ctx)) })
        .method::<m::Reset, _, _>(|ctx: RpcContext, _| async move {
            let sec = &ctx.services.security;
            sec.reset_emergency(ctx.actor()).await.map_err(security_to_rpc)?;
            Ok(status(&ctx))
        });
}

/// Stop All AI (§52): every agent, agent terminal and quality run. The
/// `emergency.stopAll` handler and embedding hosts (the desktop tray's native
/// *Stop All AI*, which must work without the webview) share this path.
pub async fn stop_all(services: &Services) -> Result<EmergencyStopResult, RpcError> {
    stop_all_as(services, services.security.user()).await
}

/// [`stop_all`] on behalf of `actor` (the audit log names a remote device).
pub async fn stop_all_as(services: &Services, actor: Actor) -> Result<EmergencyStopResult, RpcError> {
    let sec = &services.security;
    let out = sec.stop_all(actor).await.map_err(security_to_rpc)?;
    let terminals = services.terminals.stop_all_agents().await;
    let mut terminals = terminals + services.quality.cancel_all();
    // Modules: only those running in this process (a disabled module started nothing).
    let active = |id: &str| services.modules.is_active(id);
    // Claude Code chat sessions (their tokens are children of the emergency root too).
    if active("claudeCode") {
        terminals += services.claude.manager.stop_all();
    }
    // Codex panel sessions (one shared app server; turns run outside the emergency tokens).
    if active("codex") {
        terminals += services.codex.stop_sessions(None).await;
    }
    // Phase 7: plugin calls (kill switch), deployments, Bug Detective runs.
    if active("plugins") {
        let killed = services.plugins.kill(None, "emergency stop").await;
        terminals += killed.calls_interrupted as usize;
    }
    if active("deploy") {
        terminals += services.deploy.cancel_all().await;
    }
    if active("detective") {
        terminals += services.detective.cancel_all().await;
    }
    // Module crates (`orkestr-mod-*`, e.g. the computer assistant: running
    // pipelines, pending confirmations, timers, cursor mode).
    for m in services.modules.linked() {
        if active(m.id()) {
            terminals += m.on_emergency_stop(services).await;
        }
    }
    // The VS Code server runs (untrusted) extension code: Stop All stops it too.
    let mut vscode = 0;
    if active("vscode") {
        vscode = usize::from(services.vscode.status().running.is_some());
        if let Err(e) = services.vscode.stop().await {
            tracing::error!(error = %e, "Stop All AI could not stop the VS Code server");
        }
    }
    // External module backends (native processes of third parties): stopped;
    // the user starts them again (`modules.start` / enabling the module).
    let modules = services.external_modules.stop_all().await;
    if modules > 0 {
        crate::external_modules::publish_changed(services, None).await;
    }
    Ok(stop_result_for(services, out, terminals + vscode + modules))
}

/// Wire form of the flags.
#[must_use]
pub fn flags_view(f: EmergencyFlags) -> EmergencyFlagsView {
    EmergencyFlagsView {
        all_stopped: f.all_stopped,
        full_auto_disabled: f.full_auto_disabled,
        network_tools_disabled: f.network_tools_disabled,
        vault_locked: f.vault_locked,
    }
}

fn status(ctx: &RpcContext) -> EmergencyStatusResult {
    let e = &ctx.services.security.emergency;
    EmergencyStatusResult {
        flags: flags_view(e.flags()),
        active_agents: u32::try_from(e.active_agents()).unwrap_or(u32::MAX),
    }
}

/// `terminals` = agent commands / agent terminals stopped by the terminal service.
fn stop_result(ctx: &RpcContext, out: EmergencyOutcome, terminals: usize) -> EmergencyStopResult {
    stop_result_for(&ctx.services, out, terminals)
}

fn stop_result_for(services: &Services, out: EmergencyOutcome, terminals: usize) -> EmergencyStopResult {
    EmergencyStopResult {
        agents_stopped: out.report.agents_stopped,
        other_stopped: out.report.other_stopped.saturating_add(u32::try_from(terminals).unwrap_or(u32::MAX)),
        approvals_cancelled: out.approvals_cancelled,
        flags: flags_view(services.security.emergency.flags()),
    }
}
