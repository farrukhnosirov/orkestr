//! Wire types of `benchmarks.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::benchmarks` and are
//! re-exported here).

#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::benchmarks::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Result of `benchmarks.models`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelBenchmarksResult {
    /// Rows, most executions first.
    pub rows: Vec<ModelBenchmarkRow>,
    /// Window used.
    pub days: u32,
}

/// Result of `benchmarks.agents`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentPerformanceResult {
    /// Rows, most executions first.
    pub rows: Vec<AgentPerformanceRow>,
    /// Window used.
    pub days: u32,
}

/// Result of `benchmarks.records`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BenchmarkRecordsResult {
    /// Records, newest first.
    pub records: Vec<BenchmarkRecord>,
}
