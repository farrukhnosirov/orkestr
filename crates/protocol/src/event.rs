//! Event envelope and kinds (§49, contract §4).
//!
//! Wire shape (camelCase, `kind` + `payload` adjacently tagged and flattened
//! into the envelope):
//!
//! ```json
//! { "seq": 42, "id": "…", "ts": "2026-10-02T10:00:00Z",
//!   "projectId": "…", "taskId": null, "agentId": null, "nodeId": null,
//!   "correlationId": null,
//!   "kind": "ProjectCreated", "payload": { "project": { … } } }
//! ```
//!
//! **Append-only:** new kinds may be added; existing kinds are never renamed
//! or removed, and payloads only gain optional fields.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{
    Actor, AgentId, AgentInstance, AgentState, Approval, ApprovalId, ApprovalStatus, AuthState, CorrelationId,
    Decision, Deployment, EventId, MemoryItem, ModelRef, Node, NodeId, Notification, Project, ProjectId,
    ProviderHealth, ProviderId, ReviewState, SnapshotId, Task, TaskId, TaskStatus, TerminalId, Timestamp, ToolCall,
    ToolCallId, ToolCallStatus, WorkspaceSnapshot,
};

// ---------------------------------------------------------------------------
// Payloads
// ---------------------------------------------------------------------------

/// `ProjectCreated` / `ProjectUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectPayload {
    /// Full project after the change.
    pub project: Project,
}

/// `ProjectDeleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectDeletedPayload {
    /// Deleted project.
    pub project_id: ProjectId,
}

/// `TaskCreated` / `TaskUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskPayload {
    /// Full task after the change.
    pub task: Task,
}

/// `TaskStatusChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskStatusChangedPayload {
    /// Task.
    pub task_id: TaskId,
    /// Previous status.
    pub from: TaskStatus,
    /// New status.
    pub to: TaskStatus,
    /// Optional reason ("dependency failed", "crash recovery", …).
    pub reason: Option<String>,
}

/// `TaskDeleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TaskDeletedPayload {
    /// Deleted task.
    pub task_id: TaskId,
    /// Its project.
    pub project_id: ProjectId,
}

/// `AgentSpawned`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentSpawnedPayload {
    /// The new agent.
    pub agent: AgentInstance,
}

/// `AgentUpdated` — the agent's row changed (usage, turns, model, worktree,
/// activity). Phase 1, appended. Carries the full instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentUpdatedPayload {
    /// The agent after the change.
    pub agent: AgentInstance,
}

/// `AgentStarted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentStartedPayload {
    /// Agent.
    pub agent_id: AgentId,
    /// Task it started working on.
    pub task_id: Option<TaskId>,
}

/// `AgentStateChanged` — drives floating robot animations (§30).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentStateChangedPayload {
    /// Agent.
    pub agent_id: AgentId,
    /// Previous state.
    pub from: AgentState,
    /// New state.
    pub to: AgentState,
    /// Short human-readable activity ("Running cargo test").
    pub activity: Option<String>,
}

/// Why an agent stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum StopReason {
    /// Finished its work.
    Completed,
    /// Stopped by a user.
    UserRequested,
    /// Budget/turn/time limit hit.
    LimitReached,
    /// Emergency stop.
    EmergencyStop,
    /// Unrecoverable error.
    Error,
    /// Core shutdown.
    Shutdown,
}

/// `AgentStopped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentStoppedPayload {
    /// Agent.
    pub agent_id: AgentId,
    /// Reason.
    pub reason: StopReason,
    /// Optional detail (redacted).
    pub detail: Option<String>,
}

/// Author of a streamed message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum MessageRole {
    /// The user.
    User,
    /// The assistant/agent.
    Assistant,
    /// System/status line.
    System,
}

/// `AgentMessage` / `ManagerMessage` — streamed output delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MessageDeltaPayload {
    /// Agent (absent for the Manager).
    pub agent_id: Option<AgentId>,
    /// Stable id of the message being streamed.
    pub message_id: String,
    /// Role.
    pub role: MessageRole,
    /// Text delta (append to previous deltas of the same message).
    pub delta: String,
    /// True on the last delta.
    pub done: bool,
}

/// `ToolCallStarted`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ToolCallStartedPayload {
    /// Tool call (input already redacted).
    pub tool_call: ToolCall,
}

/// `ToolCallFinished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ToolCallFinishedPayload {
    /// Tool call.
    pub tool_call_id: ToolCallId,
    /// Final status.
    pub status: ToolCallStatus,
    /// Short output summary.
    pub output_summary: Option<String>,
    /// Duration in ms.
    pub duration_ms: u64,
}

/// File change kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum FileChangeKind {
    /// Created.
    Created,
    /// Modified.
    Modified,
    /// Deleted.
    Deleted,
    /// Renamed (see `oldPath`).
    Renamed,
}

/// `FileChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileChangedPayload {
    /// Path relative to the workspace root.
    pub path: String,
    /// Previous path for renames.
    pub old_path: Option<String>,
    /// Kind.
    pub change: FileChangeKind,
    /// Who caused the change (`external` when not made through Orkestr). Added in Phase 1.
    #[serde(default)]
    pub actor: FileChangeActor,
    /// Agent that made the change when `actor` is `agent`. Added in Phase 1.
    #[serde(default)]
    pub agent_id: Option<AgentId>,
}

/// Who changed a file (drives agent change markers in the Files/Code panels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FileChangeActor {
    /// The user, through an Orkestr client.
    User,
    /// An agent (see `agentId`).
    Agent,
    /// Outside Orkestr (another editor, a build tool, a VCS checkout), detected by the watcher.
    #[default]
    External,
}

/// `BuildStarted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BuildStartedPayload {
    /// Build run id.
    pub build_id: String,
    /// Command line (redacted).
    pub command: String,
}

/// `BuildSucceeded` / `BuildFailed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BuildFinishedPayload {
    /// Build run id.
    pub build_id: String,
    /// Exit code.
    pub exit_code: Option<i32>,
    /// Duration in ms.
    pub duration_ms: u64,
    /// Summary (first errors for failures).
    pub summary: String,
}

/// `TestRunFinished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestRunFinishedPayload {
    /// Test run id.
    pub run_id: String,
    /// Passed tests.
    pub passed: u32,
    /// Failed tests.
    pub failed: u32,
    /// Skipped tests.
    pub skipped: u32,
    /// Duration in ms.
    pub duration_ms: u64,
    /// Summary.
    pub summary: String,
}

/// `ReviewFinished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewFinishedPayload {
    /// Reviewer agent.
    pub reviewer_agent_id: Option<AgentId>,
    /// Verdict.
    pub verdict: ReviewState,
    /// Number of findings.
    pub findings: u32,
    /// Summary.
    pub summary: String,
}

/// `ApprovalRequested`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ApprovalRequestedPayload {
    /// The approval.
    pub approval: Approval,
}

/// `ApprovalResolved`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ApprovalResolvedPayload {
    /// Approval.
    pub approval_id: ApprovalId,
    /// Final status.
    pub status: ApprovalStatus,
    /// Who resolved it.
    pub resolved_by: Option<Actor>,
}

/// `ProviderStatusChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderStatusChangedPayload {
    /// Provider.
    pub provider_id: ProviderId,
    /// Health.
    pub health: ProviderHealth,
    /// Auth state.
    pub auth_state: AuthState,
    /// Detail (redacted).
    pub detail: Option<String>,
}

/// `ProviderRateLimited`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderRateLimitedPayload {
    /// Provider.
    pub provider_id: ProviderId,
    /// Model.
    pub model: Option<String>,
    /// Seconds until retry is allowed.
    pub retry_after_secs: Option<u64>,
}

/// `ProviderFallback` — explicit user-visible model switch (§7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderFallbackPayload {
    /// Previous model.
    pub from: ModelRef,
    /// New model.
    pub to: ModelRef,
    /// Why ("rate limited", "quota exceeded", …).
    pub reason: String,
    /// Display name of the failed AI source (ADR-0051).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_name: Option<String>,
    /// Display name of the AI source switched to (ADR-0051).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to_name: Option<String>,
}

/// `BudgetThreshold`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BudgetThresholdPayload {
    /// Budget owner description ("project", "task", "provider", …).
    pub scope: String,
    /// Amount spent in USD.
    pub spent_usd: f64,
    /// Limit in USD.
    pub limit_usd: f64,
    /// spent / limit.
    pub fraction: f64,
}

/// `SnapshotCreated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SnapshotCreatedPayload {
    /// The snapshot.
    pub snapshot: WorkspaceSnapshot,
}

/// What a rollback restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum RollbackScope {
    /// Only the changes of one task.
    Task,
    /// The whole workspace.
    Workspace,
}

/// `RollbackPerformed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RollbackPerformedPayload {
    /// Snapshot restored.
    pub snapshot_id: SnapshotId,
    /// Scope.
    pub scope: RollbackScope,
    /// Files restored.
    pub files_restored: u32,
    /// Safety snapshot taken right before the rollback.
    pub pre_rollback_snapshot_id: Option<SnapshotId>,
}

/// `TerminalOutput`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TerminalOutputPayload {
    /// Terminal session.
    pub terminal_id: TerminalId,
    /// UTF-8 (lossy) output chunk including ANSI sequences.
    pub data: String,
    /// Absolute byte offset of `data` in the session's output stream (for
    /// de-duplicating against `terminal.history`). Added in Phase 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub offset: Option<u64>,
}

/// `TerminalExited`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TerminalExitedPayload {
    /// Terminal session.
    pub terminal_id: TerminalId,
    /// Exit code if known.
    pub exit_code: Option<i32>,
}

/// `NodeStatus`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NodeStatusPayload {
    /// Node snapshot.
    pub node: Node,
    /// Detailed live resource sample (per-core CPU, swap, core process, top
    /// processes). Present on the 2 s heartbeat of the local node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sample: Option<crate::methods::nodes::ResourceSample>,
}

/// `SettingsChanged` — application settings were updated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingsChangedPayload {
    /// Settings after the change.
    pub settings: crate::methods::settings::AppSettings,
    /// camelCase names of the fields that changed.
    pub changed: Vec<String>,
}

/// `NodeOffline`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NodeOfflinePayload {
    /// Node.
    pub node_id: NodeId,
    /// Last heartbeat.
    pub last_seen_at: Option<Timestamp>,
}

/// `SyncCompleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SyncCompletedPayload {
    /// Backend name (`local-only`, `self-hosted`, `cloud`).
    pub backend: String,
    /// Items synced.
    pub items: u64,
    /// Bytes transferred.
    pub bytes: u64,
    /// Conflicts detected.
    pub conflicts: u32,
}

/// `DeploymentFinished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeploymentFinishedPayload {
    /// Deployment.
    pub deployment: Deployment,
}

/// `MemoryUpdated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MemoryUpdatedPayload {
    /// The memory item after the change.
    pub item: MemoryItem,
    /// True when the item was deleted.
    pub deleted: bool,
}

/// `DecisionRecorded`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DecisionRecordedPayload {
    /// The decision.
    pub decision: Decision,
}

/// Scope of an emergency stop (§52).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "scope", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum EmergencyScope {
    /// Stop all AI activity.
    All,
    /// Stop one project.
    Project {
        /// Project.
        project_id: ProjectId,
    },
    /// Stop one agent.
    Agent {
        /// Agent.
        agent_id: AgentId,
    },
}

/// `EmergencyStop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EmergencyStopPayload {
    /// Scope.
    pub scope: EmergencyScope,
    /// Agents stopped.
    pub agents_stopped: u32,
    /// Who triggered it.
    pub triggered_by: Actor,
}

/// `EmergencyFlagsChanged` — the persisted emergency flags changed (re-arm,
/// Stop All, FullAuto / network tools switched off or on, vault lock), so
/// every window and client can show the current state without polling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EmergencyFlagsChangedPayload {
    /// The flags now in effect.
    pub flags: crate::methods::emergency::EmergencyFlagsView,
}

/// `VsCodeStatusChanged` — the embedded VS Code server changed state
/// (installed, started, stopped, crashed, …). Never carries the connection token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeStatusPayload {
    /// The status now in effect.
    pub status: crate::methods::vscode::VsCodeStatus,
}

/// `VsCodeProgress` — download / verify / extract progress of the VS Code
/// server package (ephemeral: not persisted in the event log).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VsCodeProgressPayload {
    /// Progress.
    pub progress: crate::methods::vscode::VsCodeProgress,
}

/// `Notification`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NotificationPayload {
    /// The notification.
    pub notification: Notification,
}

/// Log level for `Log` events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum LogLevel {
    /// Trace.
    Trace,
    /// Debug.
    Debug,
    /// Info.
    Info,
    /// Warn.
    Warn,
    /// Error.
    Error,
}

/// `Log` — structured, already redacted log line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogPayload {
    /// Level.
    pub level: LogLevel,
    /// Source module/target.
    pub target: String,
    /// Message.
    pub message: String,
    /// Structured fields.
    pub fields: serde_json::Value,
}

/// `ManagerMessageAdded` — a complete Manager conversation message was stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManagerMessageAddedPayload {
    /// The message.
    pub message: crate::methods::manager::ManagerChatMessage,
    /// Whether the Manager is still working on a reply for this project.
    pub busy: bool,
}

/// `ManagerPlanUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManagerPlanPayload {
    /// The plan after the change.
    pub plan: crate::methods::manager::ManagerPlan,
}

/// `ManagerRunUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ManagerRunPayload {
    /// The run after the change.
    pub run: crate::methods::manager::ManagerRun,
}

/// `ReviewUpdated` (Phase 2, review-consensus).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewPayload {
    /// The review after the change.
    pub review: crate::methods::reviews::Review,
}

/// `ConsensusUpdated` (Phase 2, review-consensus).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConsensusPayload {
    /// The consensus run after the change.
    pub run: crate::methods::consensus::ConsensusRun,
}

/// `ArchitectureMapUpdated` — a scan stored a new architecture snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArchitectureMapUpdatedPayload {
    /// Project.
    pub project_id: ProjectId,
    /// New snapshot.
    pub snapshot_id: String,
    /// Counts of the new map.
    pub stats: crate::methods::architecture::ArchStats,
    /// Nodes added versus the previous snapshot.
    pub added_nodes: u32,
    /// Nodes removed versus the previous snapshot.
    pub removed_nodes: u32,
    /// Nodes changed versus the previous snapshot.
    pub changed_nodes: u32,
    /// Edges added or removed versus the previous snapshot.
    pub changed_edges: u32,
    /// The refresh was triggered by file changes (not by a user request).
    pub automatic: bool,
}

/// Payload of `MergeProposalUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeProposalPayload {
    /// The proposal after the change.
    pub proposal: crate::methods::merge::MergeManagerProposal,
}

/// `TeamUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TeamPayload {
    /// The team after the change.
    pub team: crate::methods::teams::TeamView,
}

/// `TeamDeleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TeamDeletedPayload {
    /// Deleted team.
    pub team_id: orkestr_domain::AgentTeamId,
}

/// `TeamLeadRunUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TeamLeadRunPayload {
    /// The lead run after the change.
    pub lead: crate::methods::teams::TeamLeadRun,
}

/// `PmDraftUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PmDraftPayload {
    /// The draft after the change.
    pub draft: crate::methods::pm::PmDraft,
}

/// `PipelineUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PipelinePayload {
    /// The pipeline after the change.
    pub pipeline: crate::methods::pipeline::TaskPipeline,
}

/// `PipelineStageChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PipelineStagePayload {
    /// Pipeline.
    pub pipeline_id: String,
    /// Project.
    pub project_id: ProjectId,
    /// Task.
    pub task_id: TaskId,
    /// Stage.
    pub stage: crate::methods::pipeline::PipelineStageKind,
    /// New status.
    pub status: crate::methods::pipeline::StageStatus,
    /// Run number of the stage (re-runs after fixes count).
    pub runs: u32,
    /// Detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
}

/// `HealingAttemptStarted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealingAttemptPayload {
    /// Pipeline.
    pub pipeline_id: String,
    /// Project.
    pub project_id: ProjectId,
    /// Task.
    pub task_id: TaskId,
    /// 1-based attempt.
    pub attempt: u32,
    /// Stage whose failure is fixed.
    pub stage: crate::methods::pipeline::PipelineStageKind,
    /// Failure signature.
    pub signature: String,
    /// Summary of the failure.
    pub summary: String,
    /// Fix model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<orkestr_domain::ModelRef>,
    /// The model was escalated.
    pub escalated: bool,
}

/// `UiConfigChanged` (Phase 3 theme engine).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UiConfigChangedPayload {
    /// `null` = the global config; otherwise the device whose override changed.
    pub device_id: Option<String>,
    /// The stored document after the change (`null` = device override removed).
    pub config: Option<crate::ui_config::UiConfig>,
    /// Version after the change.
    pub version: u64,
}

/// `UiThemesChanged` (Phase 3 theme engine).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UiThemesChangedPayload {
    /// Theme id.
    pub theme_id: String,
    /// Deleted (otherwise saved).
    pub deleted: bool,
}

/// `UiPatchProposed` — the AI Manager proposes a UI configuration change
/// (§29). The UI previews it and the user keeps (`ui.applyPatch`) or
/// discards it. Published on `global` (the project is in the payload).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UiPatchProposedPayload {
    /// Proposal id (UUID v7).
    pub proposal_id: String,
    /// Project whose Manager proposed it.
    pub project_id: Option<ProjectId>,
    /// Author.
    pub author: crate::ui_patch::UiPatchActor,
    /// One-line, user-facing summary.
    pub summary: String,
    /// The patch (already shape-checked against the schema).
    pub patch: Vec<crate::ui_patch::UiPatchOp>,
}

/// `UiConfigPatched` — a validated patch was stored as a new version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UiConfigPatchedPayload {
    /// New version.
    pub version: u64,
    /// Author.
    pub author: crate::ui_patch::UiPatchActor,
    /// Summary.
    pub summary: String,
    /// The stored document.
    pub config: crate::ui_config::UiConfig,
    /// The proposal it applied, if any.
    pub proposal_id: Option<String>,
}

/// `VoiceCommand` — a voice (or HUD-typed) command was handled (§33). Carries
/// the transcript and the parsed intent only; audio is never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VoiceCommandPayload {
    /// What the user said.
    pub transcript: String,
    /// Parsed intent id.
    pub intent: String,
    /// Outcome code.
    pub outcome: String,
    /// How the command started.
    pub source: crate::methods::voice::VoiceCommandSource,
}

// ---------------------------------------------------------------------------
// Kinds
// ---------------------------------------------------------------------------

/// Kinds that are broadcast but not persisted ([`EventKind::is_ephemeral`]).
/// `EPHEMERAL_EVENT_KINDS` in `@orkestr/protocol` mirrors this list (a test
/// keeps them equal).
pub const EPHEMERAL_KIND_NAMES: &[&str] = &[
    "TerminalOutput",
    "AgentMessage",
    "ManagerMessage",
    "NodeStatus",
    "AgentUpdated",
    "ManagerMessageAdded",
    "SchedulerUpdated",
    "VsCodeProgress",
    "ExtensionInstallProgress",
    "LspMessage",
    "LspStatus",
    "ClaudeCodeEvent",
    "ClaudeCodeStatus",
    "CodexEvent",
    "CodexStatus",
    "CodexAccount",
    "DeploymentProgress",
    "VsCodeBridgeSignal",
    "JarvisMessage",
    "ComputerCursor",
    "ModuleInvoke",
    "ModuleEmitted",
    "ModuleLog",
    "ModuleStatusItem",
];

macro_rules! event_kinds {
    ($( $(#[$m:meta])* $variant:ident($payload:ty) ),* $(,)?) => {
        /// All event kinds. Adjacently tagged: `{"kind": "...", "payload": {...}}`.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(tag = "kind", content = "payload")]
        #[ts(export)]
        pub enum EventKind {
            $( $(#[$m])* $variant($payload), )*
        }

        impl EventKind {
            /// Names of all kinds, in declaration order.
            pub const NAMES: &'static [&'static str] = &[ $( stringify!($variant) ),* ];

            /// High-volume streaming kinds that are broadcast but **not** persisted
            /// in the event log (terminal output and message deltas have their own
            /// history stores). Their `seq` numbers therefore appear as gaps in
            /// `events.replay`; clients must not treat such gaps as data loss.
            #[must_use]
            pub fn is_ephemeral(&self) -> bool {
                EPHEMERAL_KIND_NAMES.contains(&self.name())
            }

            /// The `kind` string of this event.
            #[must_use]
            pub fn name(&self) -> &'static str {
                match self {
                    $( EventKind::$variant(_) => stringify!($variant), )*
                }
            }
        }
    };
}

event_kinds! {
    /// A project was created.
    ProjectCreated(ProjectPayload),
    /// A project was updated (including opened/archived).
    ProjectUpdated(ProjectPayload),
    /// A project was deleted.
    ProjectDeleted(ProjectDeletedPayload),
    /// A task was created.
    TaskCreated(TaskPayload),
    /// A task was updated.
    TaskUpdated(TaskPayload),
    /// A task changed status.
    TaskStatusChanged(TaskStatusChangedPayload),
    /// An agent was spawned.
    AgentSpawned(AgentSpawnedPayload),
    /// An agent started working.
    AgentStarted(AgentStartedPayload),
    /// An agent changed state.
    AgentStateChanged(AgentStateChangedPayload),
    /// An agent stopped.
    AgentStopped(AgentStoppedPayload),
    /// Streamed agent output delta.
    AgentMessage(MessageDeltaPayload),
    /// Tool call started.
    ToolCallStarted(ToolCallStartedPayload),
    /// Tool call finished.
    ToolCallFinished(ToolCallFinishedPayload),
    /// A file changed in a workspace.
    FileChanged(FileChangedPayload),
    /// A build started.
    BuildStarted(BuildStartedPayload),
    /// A build failed.
    BuildFailed(BuildFinishedPayload),
    /// A build succeeded.
    BuildSucceeded(BuildFinishedPayload),
    /// A test run finished.
    TestRunFinished(TestRunFinishedPayload),
    /// A review finished.
    ReviewFinished(ReviewFinishedPayload),
    /// An approval is requested.
    ApprovalRequested(ApprovalRequestedPayload),
    /// An approval was resolved.
    ApprovalResolved(ApprovalResolvedPayload),
    /// Provider health/auth changed.
    ProviderStatusChanged(ProviderStatusChangedPayload),
    /// Provider rate limited.
    ProviderRateLimited(ProviderRateLimitedPayload),
    /// Model fallback happened.
    ProviderFallback(ProviderFallbackPayload),
    /// A budget threshold was crossed.
    BudgetThreshold(BudgetThresholdPayload),
    /// A snapshot was created.
    SnapshotCreated(SnapshotCreatedPayload),
    /// A rollback was performed.
    RollbackPerformed(RollbackPerformedPayload),
    /// Terminal output chunk.
    TerminalOutput(TerminalOutputPayload),
    /// Terminal exited.
    TerminalExited(TerminalExitedPayload),
    /// Node status heartbeat.
    NodeStatus(NodeStatusPayload),
    /// Node went offline.
    NodeOffline(NodeOfflinePayload),
    /// Sync finished.
    SyncCompleted(SyncCompletedPayload),
    /// Deployment finished.
    DeploymentFinished(DeploymentFinishedPayload),
    /// Memory changed.
    MemoryUpdated(MemoryUpdatedPayload),
    /// Decision recorded.
    DecisionRecorded(DecisionRecordedPayload),
    /// Streamed Manager output delta.
    ManagerMessage(MessageDeltaPayload),
    /// Emergency stop executed.
    EmergencyStop(EmergencyStopPayload),
    /// User notification.
    Notification(NotificationPayload),
    /// Structured log line.
    Log(LogPayload),
    /// A task was deleted (Phase 1, appended).
    TaskDeleted(TaskDeletedPayload),
    /// Application settings changed.
    SettingsChanged(SettingsChangedPayload),
    /// An agent instance changed (usage, turns, model, activity). Phase 1, appended.
    AgentUpdated(AgentUpdatedPayload),
    /// A Manager conversation message was stored (ephemeral; history via `manager.history`). Phase 1, appended.
    ManagerMessageAdded(ManagerMessageAddedPayload),
    /// A Manager plan was proposed or changed. Phase 1, appended.
    ManagerPlanUpdated(ManagerPlanPayload),
    /// A Manager run changed (progress, status, report). Phase 1, appended.
    ManagerRunUpdated(ManagerRunPayload),
    /// A code review (standard or adversarial) was created or changed. Phase 2, appended.
    ReviewUpdated(ReviewPayload),
    /// A consensus run was created or changed. Phase 2, appended.
    ConsensusUpdated(ConsensusPayload),
    /// A new Architecture Map snapshot was stored (§21). Phase 2, appended.
    ArchitectureMapUpdated(ArchitectureMapUpdatedPayload),
    /// A Merge Manager proposal changed (analysis, approval, progress, conflicts, result). Phase 2, appended.
    MergeProposalUpdated(MergeProposalPayload),
    /// The parallel scheduler's running / queued / waiting picture or its settings changed. Phase 2, appended.
    SchedulerUpdated(crate::methods::scheduler::SchedulerUpdatedPayload),
    /// Two agents in separate worktrees are predicted to conflict on merge. Phase 2, appended.
    MergeRiskDetected(crate::methods::scheduler::MergeRiskPayload),
    /// An Agent Team was created or changed (members, policies, assignments). Phase 2, appended.
    TeamUpdated(TeamPayload),
    /// An Agent Team was deleted. Phase 2, appended.
    TeamDeleted(TeamDeletedPayload),
    /// A team lead's delegated task changed (sub-tasks, status). Phase 2, appended.
    TeamLeadRunUpdated(TeamLeadRunPayload),
    /// An AI Product Manager draft was created, edited, approved or discarded. Phase 2, appended.
    PmDraftUpdated(PmDraftPayload),
    /// A task's quality pipeline changed (stages, healing attempts, status). Phase 2, appended.
    PipelineUpdated(PipelinePayload),
    /// A quality-pipeline stage changed status. Phase 2, appended.
    PipelineStageChanged(PipelineStagePayload),
    /// A Self-Healing fix attempt started. Phase 2, appended.
    HealingAttemptStarted(HealingAttemptPayload),
    /// The UI config (global or one device override) changed. Phase 3, appended.
    UiConfigChanged(UiConfigChangedPayload),
    /// A user theme was saved or deleted. Phase 3, appended.
    UiThemesChanged(UiThemesChangedPayload),
    /// The AI Manager proposed a UI change (preview, then keep / discard). Phase 3, appended.
    UiPatchProposed(UiPatchProposedPayload),
    /// A UI config patch was stored. Phase 3, appended.
    UiConfigPatched(UiConfigPatchedPayload),
    /// A voice command was handled (transcript + intent, never audio). Phase 3, appended.
    VoiceCommand(VoiceCommandPayload),
    /// The emergency flags changed (re-arm, stop, FullAuto / network / vault switches). Appended.
    EmergencyFlagsChanged(EmergencyFlagsChangedPayload),
    /// The embedded VS Code server changed state. Appended.
    VsCodeStatusChanged(VsCodeStatusPayload),
    /// VS Code server install progress (ephemeral). Appended.
    VsCodeProgress(VsCodeProgressPayload),
    /// Installed extensions or editor appearance preferences changed (ADR-0025). Appended.
    ExtensionsChanged(crate::methods::extensions::ExtensionsChangedPayload),
    /// Download / install progress of an extension (ephemeral). Appended.
    ExtensionInstallProgress(crate::methods::extensions::ExtensionInstallProgressPayload),
    /// One message from a language server (ephemeral, topic `lsp:<sessionId>` only). Appended.
    LspMessage(crate::methods::lsp::LspMessagePayload),
    /// Language server session state (ephemeral). Appended.
    LspStatus(crate::methods::lsp::LspStatusPayload),
    /// One item of a Claude Code chat session (ephemeral, topic `claude:<sessionId>` only). Appended.
    ClaudeCodeEvent(crate::methods::claude_code::ClaudeCodeEventPayload),
    /// A Claude Code chat session changed state (ephemeral; `claude:<sessionId>` + `project:<id>`). Appended.
    ClaudeCodeStatus(crate::methods::claude_code::ClaudeCodeStatusPayload),
    /// A VS Code extension command ran through the Orkestr bridge (result or error). Appended.
    VsCodeCommandExecuted(crate::methods::vscode::VsCodeCommandExecutedPayload),
    /// A paired device completed an E2E handshake (Phase 4, ADR-0030). Appended.
    RemoteSessionOpened(crate::methods::remote::RemoteSessionPayload),
    /// A remote session was closed by revocation / kill switch. Appended.
    RemoteSessionRevoked(crate::methods::remote::RemoteSessionPayload),
    /// A device was authorized after pairing. Appended.
    DeviceAuthorized(crate::methods::remote::DeviceAuthorizedPayload),
    /// A device was revoked. Appended.
    DeviceRevoked(crate::methods::remote::DeviceRevokedPayload),
    /// A worker node was enrolled (Phase 6, ADR-0033). Appended.
    NodeRegistered(crate::methods::nodes::NodeRegisteredPayload),
    /// A job was placed on a node under a new lease epoch (Phase 6). Appended.
    JobAssigned(crate::methods::jobs::JobAssignedPayload),
    /// Progress of a remote job (worker → coordinator, fenced by epoch; Phase 6). Appended.
    JobProgress(crate::methods::jobs::JobProgressPayload),
    /// A job checkpoint was taken (Phase 6). Appended.
    JobCheckpointed(crate::methods::jobs::JobCheckpointedPayload),
    /// A job moved to another node (planned or after lease expiry; Phase 6). Appended.
    JobMigrated(crate::methods::jobs::JobMigratedPayload),
    /// A model was distributed to a node and verified (Phase 6, ADR-0039). Appended.
    ModelDistributed(crate::methods::models::ModelDistributedPayload),
    /// A plugin was installed (Phase 7, ADR-0034). Appended.
    PluginInstalled(crate::methods::plugins::PluginInstalledPayload),
    /// A plugin changed state (enabled, disabled, killed, quarantined, uninstalled). Appended.
    PluginStateChanged(crate::methods::plugins::PluginStateChangedPayload),
    /// A plugin host call was denied (audited). Appended.
    PluginCallDenied(crate::methods::plugins::PluginCallDeniedPayload),
    /// Marketplace sources / installs / keys changed (Phase 7, ADR-0040). Appended.
    MarketplaceUpdated(crate::methods::marketplace::MarketplaceUpdatedPayload),
    /// A deployment started (Phase 7, ADR-0041). Appended.
    DeploymentStarted(crate::methods::deploy::DeploymentStartedPayload),
    /// Deployment progress (ephemeral). Appended.
    DeploymentProgress(crate::methods::deploy::DeploymentProgressPayload),
    /// A health check went up / down (Phase 7, ADR-0042). Appended.
    HealthCheckChanged(crate::methods::monitor::HealthCheckChangedPayload),
    /// An alert was raised (or re-raised while open). Appended.
    AlertRaised(crate::methods::monitor::AlertPayload),
    /// An alert was resolved. Appended.
    AlertResolved(crate::methods::monitor::AlertPayload),
    /// A Bug Detective incident was opened (Phase 7, ADR-0042). Appended.
    IncidentOpened(crate::methods::detective::IncidentOpenedPayload),
    /// A Bug Detective incident changed stage. Appended.
    IncidentStageChanged(crate::methods::detective::IncidentStageChangedPayload),
    /// A dashboard was saved or deleted (Phase 7). Appended.
    DashboardChanged(crate::methods::dashboards::DashboardChangedPayload),
    /// The computer assistant ran / proposed / rejected a command, or a timer fired (ADR-0035). Appended.
    ComputerCommand(crate::methods::computer::ComputerCommandPayload),
    /// One item of a Codex chat session (ephemeral, topic `codex:<sessionId>` only, ADR-0047). Appended.
    CodexEvent(crate::methods::codex::CodexEventPayload),
    /// A Codex chat session changed state (ephemeral; `codex:<sessionId>` + `project:<id>`). Appended.
    CodexStatus(crate::methods::codex::CodexStatusPayload),
    /// Codex sign-in progress / account change (ephemeral, global). Appended.
    CodexAccount(crate::methods::codex::CodexAccountPayload),
    /// The embedded VS Code asked Orkestr for focus / its palette (ephemeral, ADR-0043). Appended.
    VsCodeBridgeSignal(crate::methods::vscode::VsCodeBridgeSignalPayload),
    /// A streamed delta of a Jarvis conversation reply (ephemeral, global, ADR-0049). Appended.
    JarvisMessage(crate::methods::jarvis::JarvisDeltaPayload),
    /// Cursor capture mode progress (ephemeral, global; ADR-0050). Appended.
    ComputerCursor(crate::methods::cursor::CursorEventPayload),
    /// The enabled module set or a module's state changed (global, Orkestr 2.0). Appended.
    ModulesChanged(crate::methods::modules::ModulesChangedPayload),
    /// A module UI asked its backend (ephemeral, global; delivered only to that module's
    /// token connections; answered with `modules.respond`). Appended.
    ModuleInvoke(crate::methods::modules::ModuleInvokePayload),
    /// A module backend emitted an event for its UI (ephemeral, global; never delivered to
    /// other modules). Appended.
    ModuleEmitted(crate::methods::modules::ModuleEmittedPayload),
    /// New lines of a module log, batched (ephemeral, global; local app connections only). Appended.
    ModuleLog(crate::methods::modules::ModuleLogPayload),
    /// A module backend changed one of its status bar items (ephemeral, global; local app
    /// connections only). Appended.
    ModuleStatusItem(crate::methods::modules::ModuleStatusItemPayload),
}

// ---------------------------------------------------------------------------
// Envelope
// ---------------------------------------------------------------------------

/// A published event (persisted in the event log, streamed to subscribers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Event {
    /// Monotonic sequence number assigned by the event bus (starts at 1).
    pub seq: u64,
    /// Unique id.
    pub id: EventId,
    /// Publish time.
    pub ts: Timestamp,
    /// Project scope.
    pub project_id: Option<ProjectId>,
    /// Task scope.
    pub task_id: Option<TaskId>,
    /// Agent scope.
    pub agent_id: Option<AgentId>,
    /// Node scope.
    pub node_id: Option<NodeId>,
    /// Correlation id (§50).
    pub correlation_id: Option<CorrelationId>,
    /// Kind + payload.
    #[serde(flatten)]
    pub kind: EventKind,
}

/// An event before the bus assigned `seq`, `id` and `ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    /// Kind + payload.
    pub kind: EventKind,
    /// Project scope.
    pub project_id: Option<ProjectId>,
    /// Task scope.
    pub task_id: Option<TaskId>,
    /// Agent scope.
    pub agent_id: Option<AgentId>,
    /// Node scope.
    pub node_id: Option<NodeId>,
    /// Correlation id; when `None` the bus uses the ambient one (if any).
    pub correlation_id: Option<CorrelationId>,
}

impl NewEvent {
    /// New event with scopes inferred from the payload where obvious.
    #[must_use]
    pub fn new(kind: EventKind) -> Self {
        let mut ev =
            Self { kind, project_id: None, task_id: None, agent_id: None, node_id: None, correlation_id: None };
        ev.infer_scopes();
        ev
    }

    /// Sets the project scope.
    #[must_use]
    pub fn project(mut self, id: ProjectId) -> Self {
        self.project_id = Some(id);
        self
    }

    /// Sets the task scope.
    #[must_use]
    pub fn task(mut self, id: TaskId) -> Self {
        self.task_id = Some(id);
        self
    }

    /// Sets the agent scope.
    #[must_use]
    pub fn agent(mut self, id: AgentId) -> Self {
        self.agent_id = Some(id);
        self
    }

    /// Sets the node scope.
    #[must_use]
    pub fn node(mut self, id: NodeId) -> Self {
        self.node_id = Some(id);
        self
    }

    /// Sets the correlation id.
    #[must_use]
    pub fn correlation(mut self, id: CorrelationId) -> Self {
        self.correlation_id = Some(id);
        self
    }

    /// Fills scope ids that are unambiguous from the payload.
    fn infer_scopes(&mut self) {
        match &self.kind {
            EventKind::ProjectCreated(p) | EventKind::ProjectUpdated(p) => self.project_id = Some(p.project.id),
            EventKind::ProjectDeleted(p) => self.project_id = Some(p.project_id),
            EventKind::TaskCreated(t) | EventKind::TaskUpdated(t) => {
                self.project_id = Some(t.task.project_id);
                self.task_id = Some(t.task.id);
            }
            EventKind::TaskStatusChanged(t) => self.task_id = Some(t.task_id),
            EventKind::TaskDeleted(t) => {
                self.project_id = Some(t.project_id);
                self.task_id = Some(t.task_id);
            }
            EventKind::AgentSpawned(a) => {
                self.agent_id = Some(a.agent.id);
                self.project_id = Some(a.agent.project_id);
                self.task_id = a.agent.task_id;
            }
            EventKind::AgentUpdated(a) => {
                self.agent_id = Some(a.agent.id);
                self.project_id = Some(a.agent.project_id);
                self.task_id = a.agent.task_id;
            }
            EventKind::AgentStarted(a) => {
                self.agent_id = Some(a.agent_id);
                self.task_id = a.task_id;
            }
            EventKind::AgentStateChanged(a) => self.agent_id = Some(a.agent_id),
            EventKind::AgentStopped(a) => self.agent_id = Some(a.agent_id),
            EventKind::AgentMessage(m) => self.agent_id = m.agent_id,
            EventKind::ToolCallStarted(t) => {
                self.agent_id = Some(t.tool_call.agent_id);
                self.task_id = t.tool_call.task_id;
            }
            EventKind::ApprovalRequested(a) => {
                self.project_id = a.approval.project_id;
                self.task_id = a.approval.task_id;
                self.agent_id = a.approval.agent_id;
            }
            EventKind::SnapshotCreated(s) => {
                self.project_id = Some(s.snapshot.project_id);
                self.task_id = s.snapshot.task_id;
            }
            EventKind::NodeStatus(n) => self.node_id = Some(n.node.id),
            EventKind::NodeOffline(n) => self.node_id = Some(n.node_id),
            EventKind::NodeRegistered(n) => self.node_id = Some(n.node.node.id),
            EventKind::JobAssigned(j) => {
                self.project_id = Some(j.project_id);
                self.task_id = Some(j.task_id);
                self.node_id = Some(j.node_id);
            }
            EventKind::JobProgress(j) => {
                self.task_id = Some(j.task_id);
                self.node_id = Some(j.node_id);
            }
            EventKind::JobCheckpointed(j) => {
                self.task_id = Some(j.checkpoint.task_id);
                self.node_id = Some(j.checkpoint.node_id);
            }
            EventKind::JobMigrated(j) => {
                self.task_id = Some(j.task_id);
                self.node_id = Some(j.to_node_id);
            }
            EventKind::ModelDistributed(m) => self.node_id = Some(m.node_id),
            EventKind::DeploymentFinished(d) => {
                self.project_id = Some(d.deployment.project_id);
                self.task_id = d.deployment.task_id;
            }
            EventKind::DeploymentStarted(d) => {
                self.project_id = Some(d.deployment.project_id);
                self.task_id = d.deployment.task_id;
            }
            EventKind::DeploymentProgress(d) => self.project_id = Some(d.project_id),
            EventKind::HealthCheckChanged(h) => self.project_id = h.project_id,
            EventKind::AlertRaised(a) | EventKind::AlertResolved(a) => self.project_id = a.alert.project_id,
            EventKind::IncidentOpened(i) => self.project_id = Some(i.incident.project_id),
            EventKind::IncidentStageChanged(i) => self.project_id = Some(i.project_id),
            EventKind::DashboardChanged(d) => self.project_id = d.project_id,
            EventKind::DecisionRecorded(d) => self.project_id = Some(d.decision.project_id),
            EventKind::ManagerMessageAdded(m) => self.project_id = Some(m.message.project_id),
            EventKind::ManagerPlanUpdated(p) => self.project_id = Some(p.plan.project_id),
            EventKind::ManagerRunUpdated(r) => self.project_id = Some(r.run.project_id),
            EventKind::ReviewUpdated(r) => {
                self.project_id = Some(r.review.project_id);
                self.task_id = Some(r.review.task_id);
            }
            EventKind::ConsensusUpdated(c) => {
                self.project_id = Some(c.run.project_id);
                self.task_id = c.run.task_id;
            }
            EventKind::ArchitectureMapUpdated(a) => self.project_id = Some(a.project_id),
            EventKind::MergeProposalUpdated(m) => self.project_id = Some(m.proposal.project_id),
            EventKind::PipelineUpdated(p) => {
                self.project_id = Some(p.pipeline.project_id);
                self.task_id = Some(p.pipeline.task_id);
            }
            EventKind::PipelineStageChanged(p) => {
                self.project_id = Some(p.project_id);
                self.task_id = Some(p.task_id);
            }
            EventKind::HealingAttemptStarted(p) => {
                self.project_id = Some(p.project_id);
                self.task_id = Some(p.task_id);
            }
            EventKind::Notification(n) => {
                self.project_id = n.notification.project_id;
                self.task_id = n.notification.task_id;
                self.agent_id = n.notification.agent_id;
            }
            EventKind::LspStatus(l) => self.project_id = Some(l.session.project_id),
            EventKind::ClaudeCodeEvent(c) => self.project_id = Some(c.project_id),
            EventKind::ClaudeCodeStatus(c) => self.project_id = Some(c.session.project_id),
            EventKind::CodexEvent(c) => self.project_id = Some(c.project_id),
            EventKind::CodexStatus(c) => self.project_id = Some(c.session.project_id),
            EventKind::EmergencyStop(e) => match e.scope {
                EmergencyScope::Project { project_id } => self.project_id = Some(project_id),
                EmergencyScope::Agent { agent_id } => self.agent_id = Some(agent_id),
                EmergencyScope::All => {}
            },
            _ => {}
        }
    }

    /// Turns the draft into a published event.
    #[must_use]
    pub fn into_event(self, seq: u64, ts: Timestamp) -> Event {
        Event {
            seq,
            id: EventId::new(),
            ts,
            project_id: self.project_id,
            task_id: self.task_id,
            agent_id: self.agent_id,
            node_id: self.node_id,
            correlation_id: self.correlation_id,
            kind: self.kind,
        }
    }
}

impl Event {
    /// The `kind` string.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        self.kind.name()
    }

    /// Terminal id for terminal events.
    #[must_use]
    pub fn terminal_id(&self) -> Option<TerminalId> {
        match &self.kind {
            EventKind::TerminalOutput(p) => Some(p.terminal_id),
            EventKind::TerminalExited(p) => Some(p.terminal_id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orkestr_domain::now;

    #[test]
    fn ephemeral_kinds_are_known_and_mirrored_in_typescript() {
        for k in EPHEMERAL_KIND_NAMES {
            assert!(EventKind::NAMES.contains(k), "unknown ephemeral kind {k}");
        }
        let ts = include_str!("../../../packages/protocol/src/index.ts");
        let start = ts.find("EPHEMERAL_EVENT_KINDS").expect("EPHEMERAL_EVENT_KINDS in @orkestr/protocol");
        let rest = &ts[start..];
        let list = &rest[rest.find('[').expect("[")..rest.find(']').expect("]")];
        let mut ts_names: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
        let mut rust: Vec<&str> = EPHEMERAL_KIND_NAMES.to_vec();
        ts_names.sort_unstable();
        rust.sort_unstable();
        assert_eq!(ts_names, rust, "packages/protocol/src/index.ts EPHEMERAL_EVENT_KINDS must match the Rust list");
    }

    #[test]
    fn envelope_is_flat_with_kind_and_payload() {
        let project = Project::new("Demo", now());
        let ev =
            NewEvent::new(EventKind::ProjectCreated(ProjectPayload { project: project.clone() })).into_event(7, now());
        assert_eq!(ev.project_id, Some(project.id));
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["seq"], 7);
        assert_eq!(v["kind"], "ProjectCreated");
        assert_eq!(v["payload"]["project"]["name"], "Demo");
        assert_eq!(v["projectId"], project.id.to_string());
        let back: Event = serde_json::from_value(v).unwrap();
        assert_eq!(back, ev);
    }

    #[test]
    fn names_match_serde_tags() {
        let ev = EventKind::Log(LogPayload {
            level: LogLevel::Info,
            target: "t".into(),
            message: "m".into(),
            fields: serde_json::Value::Null,
        });
        assert_eq!(serde_json::to_value(&ev).unwrap()["kind"], ev.name());
        assert!(EventKind::NAMES.contains(&"EmergencyStop"));
    }

    #[test]
    fn contract_minimum_kinds_present() {
        let required = [
            "ProjectCreated",
            "ProjectUpdated",
            "ProjectDeleted",
            "TaskCreated",
            "TaskUpdated",
            "TaskStatusChanged",
            "AgentSpawned",
            "AgentStarted",
            "AgentStateChanged",
            "AgentStopped",
            "AgentMessage",
            "ToolCallStarted",
            "ToolCallFinished",
            "FileChanged",
            "BuildStarted",
            "BuildFailed",
            "BuildSucceeded",
            "TestRunFinished",
            "ReviewFinished",
            "ApprovalRequested",
            "ApprovalResolved",
            "ProviderStatusChanged",
            "ProviderRateLimited",
            "ProviderFallback",
            "BudgetThreshold",
            "SnapshotCreated",
            "RollbackPerformed",
            "TerminalOutput",
            "TerminalExited",
            "NodeStatus",
            "NodeOffline",
            "SyncCompleted",
            "DeploymentFinished",
            "MemoryUpdated",
            "DecisionRecorded",
            "ManagerMessage",
            "EmergencyStop",
            "Notification",
            "Log",
        ];
        for k in required {
            assert!(EventKind::NAMES.contains(&k), "missing event kind {k}");
        }
    }
}
