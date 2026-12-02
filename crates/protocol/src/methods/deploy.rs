//! `environments.*` and `deploy.*` — environments CRUD, deployment adapters,
//! plan / start / cancel / logs / rollback (Phase 7, ADR-0041). **Owner: WP4**
//! (crate `orkestr-deploy`, handlers `crates/modules/deploy/src/rpc/deploy.rs`).
//!
//! Deploys to protected environments (Production is always protected) go
//! through the Dangerous Action Guard: `deploy.start` returns the deployment
//! in `AwaitingApproval` with the approval id; it runs after approval.
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_deploy::api`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{Deployment, DeploymentId, DeploymentStatus, ProjectId};

/// `deploy.logs` result (redacted).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeployLogsResult {
    /// Lines from `offset`.
    pub lines: Vec<String>,
    /// Offset for the next call.
    pub next_offset: u64,
    /// The deployment finished (no more lines).
    pub complete: bool,
}

/// `DeploymentStarted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeploymentStartedPayload {
    /// The deployment.
    pub deployment: Deployment,
}

/// `DeploymentProgress` (ephemeral).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeploymentProgressPayload {
    /// Deployment.
    pub deployment_id: DeploymentId,
    /// Project.
    pub project_id: ProjectId,
    /// Status.
    pub status: DeploymentStatus,
    /// Current step.
    pub step: String,
    /// Last log line (redacted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
}
