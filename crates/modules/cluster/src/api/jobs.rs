//! Wire types of `jobs.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::jobs` and are
//! re-exported here).

use orkestr_domain::{JobId, LeaseEpoch, NodeId, TaskId};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::jobs::*;
use orkestr_protocol::rpc_method;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Result of `jobs.offer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobOfferResult {
    /// Accepted.
    pub accepted: bool,
    /// Echoed epoch.
    pub epoch: LeaseEpoch,
    /// Reject reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// `jobs.submit` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitJobParams {
    /// Task the job executes.
    pub task_id: TaskId,
    /// What to run and where it may run (`jobId`, `taskId`, `projectId` are filled by the core).
    pub spec: JobSubmitSpec,
}

/// User-supplied part of a [`JobSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobSubmitSpec {
    /// Kind.
    pub kind: JobKind,
    /// Requirements.
    #[serde(default)]
    pub requirements: Requirements,
    /// Estimate.
    #[serde(default)]
    pub estimate: ResourceEstimate,
    /// Needs.
    #[serde(default)]
    pub needs: Needs,
    /// Affinity.
    #[serde(default)]
    pub affinity: Affinity,
}

/// `jobs.list` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListJobsParams {
    /// Filter by task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task_id: Option<TaskId>,
    /// Filter by node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub node_id: Option<NodeId>,
    /// Only non-terminal jobs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub active_only: Option<bool>,
}

/// `jobs.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListJobsResult {
    /// Jobs (newest first).
    pub jobs: Vec<JobView>,
}

/// `jobs.get` params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobIdParams {
    /// Job.
    pub job_id: JobId,
}

/// `jobs.migrate` params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MigrateJobParams {
    /// Job.
    pub job_id: JobId,
    /// Target node (scheduler picks when unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target_node_id: Option<NodeId>,
}

/// `jobs.cancel` (UI) params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CancelJobParams {
    /// Job.
    pub job_id: JobId,
    /// Kill now instead of stopping at the next safe point.
    #[serde(default)]
    pub immediate: bool,
}

/// Result carrying one job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobResult {
    /// The job.
    pub job: JobView,
}

/// Worker-side `jobs.drain` / `node.jobCancel` params (fenced by epoch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WorkerJobParams {
    /// Job.
    pub job_id: JobId,
    /// Epoch the coordinator believes current.
    pub epoch: LeaseEpoch,
    /// Cancel only: kill now.
    #[serde(default)]
    pub immediate: bool,
}

/// Result of worker-side `jobs.drain`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrainJobResult {
    /// Final checkpoint.
    pub checkpoint: JobCheckpoint,
}

/// Result of worker-side `node.jobCancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WorkerCancelResult {
    /// Whether a running job was stopped.
    pub cancelled: bool,
}

rpc_method!(
    /// `jobs.submit` — place and run a task on the best node (Phase 6).
    Submit, "jobs.submit", SubmitJobParams, JobResult
);

rpc_method!(
    /// `jobs.list`.
    List, "jobs.list", ListJobsParams, ListJobsResult
);

rpc_method!(
    /// `jobs.get`.
    Get, "jobs.get", JobIdParams, JobResult
);

rpc_method!(
    /// `jobs.migrate` — planned migration to another node.
    Migrate, "jobs.migrate", MigrateJobParams, JobResult
);

rpc_method!(
    /// `jobs.cancel` — cancel a job (UI).
    Cancel, "jobs.cancel", CancelJobParams, JobResult
);

rpc_method!(
    /// Worker side `jobs.offer` (coordinator → worker).
    Offer, "jobs.offer", JobOffer, JobOfferResult
);

rpc_method!(
    /// Worker side `jobs.drain` — run to the next safe point and return a final checkpoint.
    Drain, "jobs.drain", WorkerJobParams, DrainJobResult
);

rpc_method!(
    /// Worker side `node.jobCancel` — stop a job (graceful or immediate).
    JobCancel, "node.jobCancel", WorkerJobParams, WorkerCancelResult
);
