//! Wire types of `architecture.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::architecture` and are
//! re-exported here).

use orkestr_domain::ProjectId;
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::architecture::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Params of `architecture.map`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchMapParams {
    /// Project.
    pub project_id: ProjectId,
    /// A stored snapshot; default the latest (a first scan runs when the
    /// project has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub snapshot_id: Option<String>,
}

/// Result of `architecture.map`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchMapResult {
    /// The map.
    pub map: ArchitectureMap,
    /// Stored snapshots, newest first.
    pub snapshots: Vec<ArchSnapshotInfo>,
}

/// Params of `architecture.refresh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchRefreshParams {
    /// Project.
    pub project_id: ProjectId,
    /// Re-parse every file instead of only changed ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub full: Option<bool>,
}

/// Result of `architecture.refresh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchRefreshResult {
    /// Latest map (the new snapshot, or the previous one when unchanged).
    pub map: ArchitectureMap,
    /// A new snapshot was stored.
    pub changed: bool,
    /// Difference to the previous snapshot (when one existed).
    pub diff: Option<ArchDiff>,
}

/// Params of `architecture.diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchDiffParams {
    /// Project.
    pub project_id: ProjectId,
    /// Older snapshot; default the one before `to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from: Option<String>,
    /// Newer snapshot; default the latest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<String>,
}

/// Result of `architecture.diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchDiffResult {
    /// The diff.
    pub diff: ArchDiff,
}
