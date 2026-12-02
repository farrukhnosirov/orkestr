//! Wire types of `detective.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::detective` and are
//! re-exported here).

use orkestr_domain::{IncidentId, ProjectId};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::detective::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `detective.open` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpenIncidentParams {
    /// Project.
    pub project_id: ProjectId,
    /// Trigger.
    pub trigger: IncidentTrigger,
    /// Title (default derived from the trigger).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Budget cap (USD; default from settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub budget_usd: Option<f64>,
}

/// Result carrying one incident.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncidentResult {
    /// The incident.
    pub incident: Incident,
}

/// `detective.list` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListIncidentsParams {
    /// Project (`None` = all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Include terminal incidents.
    #[serde(default)]
    pub include_closed: bool,
    /// Max rows (newest first; default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `detective.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListIncidentsResult {
    /// Incidents.
    pub incidents: Vec<Incident>,
}

/// Params naming one incident (approvals, cancel).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncidentActionParams {
    /// Incident.
    pub incident_id: IncidentId,
    /// Note / reason (audited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

/// Bug Detective settings (`detective.settings` / `detective.setSettings`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DetectiveSettings {
    /// Open an incident automatically on `AlertRaised` for alerts that carry
    /// a project (default off).
    pub auto_open_on_alert: bool,
    /// Default budget cap per incident in USD, `(0, 1000]` (default 2).
    pub default_budget_usd: f64,
    /// Fix attempts when the fix's tests fail, `1..=5` (default 2).
    pub max_fix_attempts: u32,
}

impl Default for DetectiveSettings {
    fn default() -> Self {
        Self { auto_open_on_alert: false, default_budget_usd: 2.0, max_fix_attempts: 2 }
    }
}
