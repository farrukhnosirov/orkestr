//! Wire types of `codex.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::codex` and are
//! re-exported here).

use orkestr_domain::{CodexSessionId, ProjectId, ProviderId, Timestamp};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::codex::*;
use orkestr_protocol::methods::terminal::TerminalSession;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `codex.status` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexStatusParams {
    /// Re-probe the binary, the account and the latest version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `codex.install` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexInstallParams {
    /// Update an existing installation to the latest version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub update: Option<bool>,
}

/// `codex.install` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexInstallResult {
    /// Installed successfully.
    pub ok: bool,
    /// Last lines of npm's output.
    pub log: String,
    /// The status afterwards.
    pub status: CodexStatus,
}

/// `codex.login` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexLoginParams {
    /// Browser (default) or device code.
    #[serde(default)]
    pub mode: CodexLoginMode,
}

/// `codex.openInTerminal` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexOpenInTerminalParams {
    /// Project whose terminal list shows the terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Run `codex login --device-auth` instead of the interactive CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub login: Option<bool>,
    /// Resume this thread (`codex resume <id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thread_id: Option<String>,
}

/// `codex.openInTerminal` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTerminalResult {
    /// The terminal.
    pub terminal: TerminalSession,
}

/// `codex.limits` params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexLimitsParams {
    /// Ignore the cache (about a minute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `codex.models` params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexModelsParams {
    /// Ignore the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `codex.models` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexModelsResult {
    /// Models (live from the CLI, or the built-in list).
    pub models: Vec<CodexModelOption>,
    /// The list is the built-in fallback (the CLI did not answer).
    pub fallback: bool,
    /// Why the live list is unavailable.
    pub error: Option<String>,
}

/// `codex.threads` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexThreadsParams {
    /// Only threads of this project's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Page size (default 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `codex.threads` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexThreadsResult {
    /// Saved threads, newest first.
    pub threads: Vec<CodexThread>,
    /// Live panel sessions (of the project, when given).
    pub live: Vec<CodexSessionInfo>,
    /// Why the list is unavailable.
    pub error: Option<String>,
}

/// `codex.start` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexStartParams {
    /// Project (its folder is the working directory).
    pub project_id: ProjectId,
    /// Resume (or fork) this saved thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thread_id: Option<String>,
    /// Fork `threadId` into a new thread instead of resuming it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fork: Option<bool>,
    /// Model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// Reasoning effort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort: Option<String>,
    /// Approval mode (default `ask`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mode: Option<CodexApprovalMode>,
}

/// `codex.send` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexSendParams {
    /// Session.
    pub session_id: CodexSessionId,
    /// Message.
    pub text: String,
}

/// Params naming one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexSessionParams {
    /// Session.
    pub session_id: CodexSessionId,
}

/// `codex.setOptions` params (applied from the next turn).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexSetOptionsParams {
    /// Session.
    pub session_id: CodexSessionId,
    /// Model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// Reasoning effort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort: Option<String>,
    /// Approval mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mode: Option<CodexApprovalMode>,
}

/// `codex.respondApproval` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexRespondApprovalParams {
    /// Session.
    pub session_id: CodexSessionId,
    /// The request.
    pub request_id: String,
    /// Decision.
    pub decision: CodexApprovalDecision,
}

/// `codex.transcript` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTranscriptParams {
    /// Thread.
    pub thread_id: String,
}

/// `codex.transcript` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTranscriptResult {
    /// The thread's items as events.
    pub events: Vec<CodexEvent>,
}

/// A Codex agent mirrored as an Orkestr template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTemplateInfo {
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Origin.
    pub origin: CodexTemplateOrigin,
    /// Source file.
    pub path: Option<String>,
    /// The mirrored template.
    pub template_id: Option<orkestr_domain::AgentTemplateId>,
}

/// `codex.templates` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTemplatesParams {
    /// Also the project's `AGENTS.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
}

/// `codex.templates` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodexTemplatesResult {
    /// Templates.
    pub templates: Vec<CodexTemplateInfo>,
}

/// Status of one engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineStatus {
    /// Engine.
    pub engine: EngineId,
    /// CLI installed.
    pub installed: bool,
    /// Signed in.
    pub signed_in: bool,
    /// CLI version.
    pub version: Option<String>,
    /// Plan / subscription.
    pub plan: Option<String>,
    /// Provider id.
    pub provider_id: Option<ProviderId>,
    /// Highest used share of the plan windows (percent), when known.
    pub limit_percent: Option<f64>,
    /// When the fullest window resets.
    pub limit_resets_at: Option<Timestamp>,
    /// Agents running on it now.
    pub running_agents: u32,
    /// Why it is not usable.
    pub reason: Option<String>,
}

/// `engines.status` params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EnginesStatusParams {
    /// Re-probe both CLIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `engines.status` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EnginesStatus {
    /// Claude Code.
    pub claude: EngineStatus,
    /// Codex.
    pub codex: EngineStatus,
    /// Configuration.
    pub config: EnginesConfig,
}

/// Where a Codex agent template comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CodexTemplateOrigin {
    /// Shipped with Orkestr.
    BuiltIn,
    /// `~/.codex/prompts/*.md` (the user's custom prompts).
    Prompt,
    /// `AGENTS.md` of the project.
    AgentsMd,
}
