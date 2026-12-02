//! `monitor.*` — infrastructure monitor: local + per-node CPU/RAM/GPU/disk
//! series, HTTP/TCP health checks, log sources (files, deployment logs,
//! `monitor.ingest` webhook) and alerts (Phase 7, ADR-0042). **Owner: WP5**
//! (crate `orkestr-monitor`, handlers `crates/modules/monitor/src/rpc/monitor.rs`).
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_monitor::api`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{AlertId, HealthCheckId, NodeId, ProjectId, Timestamp};

/// Check state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum CheckState {
    /// Not run yet.
    Unknown,
    /// Passing.
    Up,
    /// Failing (after `failureThreshold` consecutive failures).
    Down,
}

/// Alert severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum AlertSeverity {
    /// Info.
    Info,
    /// Warning.
    Warning,
    /// Critical.
    Critical,
}

/// Alert state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum AlertState {
    /// Firing.
    Open,
    /// Acknowledged, still firing.
    Acknowledged,
    /// Condition cleared.
    Resolved,
}

/// What raised an alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum AlertSource {
    /// A health check went down.
    Check {
        /// Check.
        check_id: HealthCheckId,
    },
    /// A metric crossed a threshold.
    Metric {
        /// Node.
        node_id: NodeId,
        /// Metric.
        metric: String,
    },
    /// Error lines in a log source.
    Log {
        /// Source.
        source_id: String,
    },
}

/// An alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Alert {
    /// Id.
    pub id: AlertId,
    /// Project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Rule id (dedup key with the source).
    pub rule: String,
    /// Severity.
    pub severity: AlertSeverity,
    /// Title.
    pub title: String,
    /// Message (redacted).
    pub message: String,
    /// Source.
    pub source: AlertSource,
    /// State.
    pub state: AlertState,
    /// Times raised while open (dedup counter).
    pub count: u32,
    /// Opened.
    pub opened_at: Timestamp,
    /// Acknowledged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub acked_at: Option<Timestamp>,
    /// Resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub resolved_at: Option<Timestamp>,
    /// How it was resolved when not by its condition clearing:
    /// `closedByUser` (`monitor.closeAlert`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub resolution: Option<String>,
}

/// `HealthCheckChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealthCheckChangedPayload {
    /// Check.
    pub check_id: HealthCheckId,
    /// Project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Name.
    pub name: String,
    /// Previous state.
    pub from: CheckState,
    /// New state.
    pub to: CheckState,
    /// Error (redacted) when down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// `AlertRaised` / `AlertResolved`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlertPayload {
    /// The alert.
    pub alert: Alert,
}
