//! Infrastructure monitor (`monitor.*`, ADR-0042). **Owner: WP5.**
//!
//! Thin adapters over [`orkestr_monitor::MonitorService`] (created and
//! started by the module's `start`). Every handler calls `start()` first
//! (idempotent): it loads persisted state and spawns the sampler / scheduler
//! loops if that has not happened yet.

use std::sync::Arc;

use orkestr_core::module_api::require_service;
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_monitor::MonitorService;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::RpcError;

use crate::methods::monitor::{
    self as m, AlertResult, AlertRuleResult, AlertRulesResult, AlertsResult, ChecksListResult, HealthCheckResult,
    IngestResult, LogSourceResult, LogSourcesResult, MetricsResult,
};

async fn svc(ctx: &RpcContext) -> Result<Arc<MonitorService>, RpcError> {
    let s = require_service::<MonitorService>(&ctx.services, crate::ID)?;
    s.start().await?;
    Ok(s)
}

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::Overview, _, _>(
            |ctx: RpcContext, p| async move { Ok(svc(&ctx).await?.overview(p.project_id).await?) },
        )
        .method::<m::Metrics, _, _>(|ctx: RpcContext, p| async move {
            let s = svc(&ctx).await?;
            Ok(MetricsResult { series: s.metrics(p.node_id, &p.metrics, p.since, p.resolution_secs) })
        })
        .method::<m::ChecksList, _, _>(|ctx: RpcContext, p| async move {
            Ok(ChecksListResult { checks: svc(&ctx).await?.checks(p.project_id) })
        })
        .method::<m::CheckUpsert, _, _>(|ctx: RpcContext, p| async move {
            Ok(HealthCheckResult { check: svc(&ctx).await?.upsert_check(p).await? })
        })
        .method::<m::CheckDelete, _, _>(|ctx: RpcContext, p| async move {
            svc(&ctx).await?.delete_check(p.check_id).await?;
            Ok(Empty {})
        })
        .method::<m::CheckRun, _, _>(|ctx: RpcContext, p| async move {
            Ok(HealthCheckResult { check: svc(&ctx).await?.run_check(p.check_id).await? })
        })
        .method::<m::LogSources, _, _>(|ctx: RpcContext, p| async move {
            let monitor = svc(&ctx).await?;
            monitor.refresh_deployment_sources().await;
            Ok(LogSourcesResult { sources: monitor.log_sources(p.project_id) })
        })
        .method::<m::Logs, _, _>(|ctx: RpcContext, p| async move { Ok(svc(&ctx).await?.logs(&p).await?) })
        .method::<m::Ingest, _, _>(|ctx: RpcContext, p| async move {
            Ok(IngestResult { accepted: svc(&ctx).await?.ingest(p).await? })
        })
        .method::<m::Alerts, _, _>(|ctx: RpcContext, p| async move {
            Ok(AlertsResult { alerts: svc(&ctx).await?.alerts(p.project_id, p.include_resolved, p.limit).await? })
        })
        .method::<m::AckAlert, _, _>(|ctx: RpcContext, p| async move {
            Ok(AlertResult { alert: svc(&ctx).await?.ack_alert(p.alert_id).await? })
        })
        .method::<m::CloseAlert, _, _>(|ctx: RpcContext, p| async move {
            Ok(AlertResult { alert: svc(&ctx).await?.close_alert(p.alert_id).await? })
        })
        .method::<m::Rules, _, _>(|ctx: RpcContext, _p: Empty| async move {
            Ok(AlertRulesResult { rules: svc(&ctx).await?.rules().await? })
        })
        .method::<m::RuleUpsert, _, _>(|ctx: RpcContext, p: m::UpsertRuleParams| async move {
            Ok(AlertRuleResult { rule: svc(&ctx).await?.upsert_rule(p.rule).await? })
        })
        .method::<m::RuleDelete, _, _>(|ctx: RpcContext, p: m::RuleIdParams| async move {
            svc(&ctx).await?.delete_rule(&p.rule_id).await?;
            Ok(Empty {})
        })
        .method::<m::SourceAdd, _, _>(|ctx: RpcContext, p: m::AddFileSourceParams| async move {
            let s = svc(&ctx).await?;
            let path = std::path::PathBuf::from(p.path.trim());
            Ok(LogSourceResult {
                source: s.add_file_source(p.name.as_deref().unwrap_or(""), path, p.project_id).await?,
            })
        })
        .method::<m::SourceRemove, _, _>(|ctx: RpcContext, p: m::LogSourceIdParams| async move {
            svc(&ctx).await?.remove_source(&p.source_id).await?;
            Ok(Empty {})
        });
}
