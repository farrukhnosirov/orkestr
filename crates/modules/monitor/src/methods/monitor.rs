//! `monitor.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::monitor` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::monitor::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Nodes, checks and alert counts.
    Overview, "monitor.overview", MonitorOverviewParams, MonitorOverview);
rpc_method!(/// Metric series.
    Metrics, "monitor.metrics", MetricsParams, MetricsResult);
rpc_method!(/// Health checks with status.
    ChecksList, "monitor.checksList", MonitorProjectParams, ChecksListResult);
rpc_method!(/// Creates / updates a health check.
    CheckUpsert, "monitor.checkUpsert", UpsertCheckParams, HealthCheckResult);
rpc_method!(/// Deletes a health check.
    CheckDelete, "monitor.checkDelete", CheckIdParams, Empty);
rpc_method!(/// Runs a check now.
    CheckRun, "monitor.checkRun", CheckIdParams, HealthCheckResult);
rpc_method!(/// Log sources.
    LogSources, "monitor.logSources", MonitorProjectParams, LogSourcesResult);
rpc_method!(/// Queries log lines (redacted).
    Logs, "monitor.logs", LogQuery, LogsResult);
rpc_method!(/// Ingests log lines (webhook).
    Ingest, "monitor.ingest", IngestParams, IngestResult);
rpc_method!(/// Alerts.
    Alerts, "monitor.alerts", AlertsParams, AlertsResult);
rpc_method!(/// Acknowledges an alert.
    AckAlert, "monitor.ackAlert", AlertIdParams, AlertResult);
rpc_method!(/// Closes an open alert by hand (resolved as `closedByUser`).
    CloseAlert, "monitor.closeAlert", AlertIdParams, AlertResult);
rpc_method!(/// Alert rules.
    Rules, "monitor.rules", Empty, AlertRulesResult);
rpc_method!(/// Creates / replaces an alert rule (validated).
    RuleUpsert, "monitor.ruleUpsert", UpsertRuleParams, AlertRuleResult);
rpc_method!(/// Deletes an alert rule (default rules are not re-seeded).
    RuleDelete, "monitor.ruleDelete", RuleIdParams, Empty);
rpc_method!(/// Adds a tailed log file source (local only).
    SourceAdd, "monitor.sourceAdd", AddFileSourceParams, LogSourceResult);
rpc_method!(/// Removes a file log source (local only).
    SourceRemove, "monitor.sourceRemove", LogSourceIdParams, Empty);

/// Every `monitor.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Overview>(MethodPolicy::read()),
        ModuleMethod::of::<Metrics>(MethodPolicy::read()),
        ModuleMethod::of::<ChecksList>(MethodPolicy::read()),
        ModuleMethod::of::<CheckUpsert>(verb_default("monitor.checkUpsert")),
        ModuleMethod::of::<CheckDelete>(verb_default("monitor.checkDelete")),
        ModuleMethod::of::<CheckRun>(MethodPolicy::expensive()),
        ModuleMethod::of::<LogSources>(MethodPolicy::read()),
        ModuleMethod::of::<Logs>(verb_default("monitor.logs")),
        ModuleMethod::of::<Ingest>(MethodPolicy::write()),
        ModuleMethod::of::<Alerts>(MethodPolicy::read()),
        ModuleMethod::of::<AckAlert>(verb_default("monitor.ackAlert")),
        ModuleMethod::of::<CloseAlert>(MethodPolicy::write()),
        ModuleMethod::of::<Rules>(MethodPolicy::read()),
        ModuleMethod::of::<RuleUpsert>(MethodPolicy::write()),
        ModuleMethod::of::<RuleDelete>(MethodPolicy::write()),
        ModuleMethod::of::<SourceAdd>(MethodPolicy::local()),
        ModuleMethod::of::<SourceRemove>(MethodPolicy::local()),
    ]
}
