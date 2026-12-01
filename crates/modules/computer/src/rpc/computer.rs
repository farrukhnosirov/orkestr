//! Computer assistant (`computer.*`, ADR-0035). Thin adapters over
//! [`orkestr_computer::ComputerService`]; the policy keeps the whole area
//! local-only. [`PlannerModel`] wires the AI planner to the provider stack
//! (the AI Manager's model, then routing — the offline Mock answers planner
//! prompts with a deterministic plan).

use std::sync::{Arc, Weak};

use async_trait::async_trait;
use orkestr_computer::cursor::CursorService;
use orkestr_computer::{ComputerError, ComputerResult, ComputerService, PlanModel};
use orkestr_core::module_api::require_service;
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_core::Services;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::RpcError;
use tokio_util::sync::CancellationToken;

use crate::methods::computer::{
    self as m, HistoryResult, MatchResult, PlanResult, ProcessesResult, SetResult, SetsResult, WindowsResult,
};

/// The assistant of the running module.
pub(crate) fn computer(ctx: &RpcContext) -> Result<Arc<ComputerService>, RpcError> {
    require_service::<ComputerService>(&ctx.services, crate::ID)
}

fn lang(l: &str) -> &str {
    if l.is_empty() {
        "en"
    } else {
        l
    }
}

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::Status, _, _>(|ctx: RpcContext, _: Empty| async move {
            let computer = computer(&ctx)?;
            computer.refresh_apps();
            Ok::<_, RpcError>(computer.status())
        })
        .method::<m::Handle, _, _>(|ctx: RpcContext, p: m::HandleParams| async move {
            let source = if p.source.is_empty() { "text" } else { p.source.as_str() };
            Ok(computer(&ctx)?.handle(&p.text, lang(&p.lang), p.plan_unknown, source).await?)
        })
        .method::<m::Match, _, _>(|ctx: RpcContext, p: m::MatchParams| async move {
            let limit = p.limit.unwrap_or(5) as usize;
            let (matches, elapsed_us) = computer(&ctx)?.match_text(&p.text, lang(&p.lang), limit).await;
            Ok::<_, RpcError>(MatchResult { matches, elapsed_us })
        })
        .method::<m::Run, _, _>(|ctx: RpcContext, p: m::RunComputerCommandParams| async move {
            Ok(computer(&ctx)?.run_command(p.set_id.as_deref(), &p.command_id, p.slots, lang(&p.lang)).await?)
        })
        .method::<m::Execute, _, _>(|ctx: RpcContext, p: m::ExecuteParams| async move {
            Ok(computer(&ctx)?.execute_steps(&p.title, p.steps, p.slots).await?)
        })
        .method::<m::Confirm, _, _>(|ctx: RpcContext, p: m::ConfirmParams| async move {
            Ok(computer(&ctx)?.confirm(&p.pending_id, p.approve).await?)
        })
        .method::<m::Plan, _, _>(|ctx: RpcContext, p: m::PlanParams| async move {
            let plan =
                computer(&ctx)?.plan(&p.text, p.plan_id.as_deref(), p.correction.as_deref(), lang(&p.lang)).await?;
            Ok::<_, RpcError>(PlanResult { plan })
        })
        .method::<m::ApprovePlan, _, _>(|ctx: RpcContext, p: m::PlanIdParams| async move {
            Ok(computer(&ctx)?.approve_plan(&p.plan_id).await?)
        })
        .method::<m::RememberPlan, _, _>(|ctx: RpcContext, p: m::RememberPlanParams| async move {
            Ok(computer(&ctx)?.remember_plan(&p.plan_id, p.phrases, p.title, p.set_id)?)
        })
        .method::<m::Catalogue, _, _>(|ctx: RpcContext, p: m::CatalogueParams| async move {
            Ok::<_, RpcError>(computer(&ctx)?.catalogue(&p))
        })
        .method::<m::ListSets, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(SetsResult { sets: computer(&ctx)?.list_sets() })
        })
        .method::<m::GetSet, _, _>(|ctx: RpcContext, p: m::SetIdParams| async move {
            Ok(SetResult { set: computer(&ctx)?.get_set(&p.set_id)? })
        })
        .method::<m::SaveSet, _, _>(|ctx: RpcContext, p: m::SaveSetParams| async move {
            Ok(SetResult { set: computer(&ctx)?.save_set(p.set)? })
        })
        .method::<m::DeleteSet, _, _>(|ctx: RpcContext, p: m::SetIdParams| async move {
            computer(&ctx)?.delete_set(&p.set_id)?;
            Ok(Empty {})
        })
        .method::<m::SetEnabled, _, _>(|ctx: RpcContext, p: m::SetEnabledParams| async move {
            Ok(SetResult { set: computer(&ctx)?.set_enabled(&p.set_id, p.enabled)? })
        })
        .method::<m::ExportSet, _, _>(|ctx: RpcContext, p: m::SetIdParams| async move {
            Ok(computer(&ctx)?.export_set(&p.set_id)?)
        })
        .method::<m::ImportSet, _, _>(|ctx: RpcContext, p: m::ImportSetParams| async move {
            Ok(SetResult { set: computer(&ctx)?.import_set(&p.json, p.replace)? })
        })
        .method::<m::Windows, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok(WindowsResult { windows: computer(&ctx)?.windows().await? })
        })
        .method::<m::Processes, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok(ProcessesResult { processes: computer(&ctx)?.processes().await? })
        })
        .method::<m::Stop, _, _>(|ctx: RpcContext, _: Empty| async move {
            if let Some(cursor) = ctx.services.module_service::<CursorService>() {
                let _ = cursor.stop("stop").await;
            }
            Ok::<_, RpcError>(computer(&ctx)?.stop().await)
        })
        .method::<m::History, _, _>(|ctx: RpcContext, p: m::HistoryParams| async move {
            Ok::<_, RpcError>(HistoryResult { entries: computer(&ctx)?.history(p.limit.unwrap_or(20) as usize) })
        });
}

/// Planner model over the provider stack.
pub(crate) struct PlannerModel(pub(crate) Weak<Services>);

#[async_trait]
impl PlanModel for PlannerModel {
    async fn complete(
        &self,
        system: String,
        user: String,
        cancel: CancellationToken,
    ) -> ComputerResult<(String, String)> {
        let s = self.0.upgrade().ok_or_else(|| ComputerError::Planner("core is shutting down".into()))?;
        match orkestr_core::oneshot::manager_complete(&s, system, user, 1_500, false, "Manager", cancel.clone()).await {
            Ok(r) => Ok(r),
            Err(_) if cancel.is_cancelled() => Err(ComputerError::Stopped),
            Err(e) => Err(ComputerError::Planner(e)),
        }
    }
}
