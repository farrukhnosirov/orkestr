//! Wire types of `claude_engine.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::claude_engine` and are
//! re-exported here).

use orkestr_domain::{ManagerConfig, ProjectId, RoutingConfig};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::claude_engine::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Params of `claudeEngine.status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeEngineStatusParams {
    /// Re-probe the binary / login and register the provider when possible.
    #[serde(default)]
    pub refresh: bool,
}

/// Params of `claudeEngine.useForEverything`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UseClaudeForEverythingParams {
    /// Model alias for the Manager and the agents (default `sonnet`).
    #[serde(default)]
    pub model: Option<String>,
}

/// Params of `claudeEngine.setModel`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetClaudeModelParams {
    /// Model alias (`sonnet`, `opus`, `haiku`, or a full model id).
    pub model: String,
}

/// Result of `claudeEngine.useForEverything`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UseClaudeForEverythingResult {
    /// Engine state afterwards.
    pub status: ClaudeEngineStatus,
    /// The new AI Manager settings (previous model kept as first fallback).
    pub manager: ManagerConfig,
    /// The new routing (every role → Claude Code, previous model as fallback).
    pub routing: RoutingConfig,
}

/// Params of `claudeEngine.agents`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeAgentsParams {
    /// Project whose `.claude/agents` to include.
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// Re-ask the CLI for its built-in agents.
    #[serde(default)]
    pub refresh: bool,
}

/// Result of `claudeEngine.agents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeAgentsResult {
    /// Agents (project first, then user, then built in).
    pub agents: Vec<ClaudeAgentDef>,
    /// Why the built-in list is missing, if so.
    #[serde(default)]
    pub builtin_error: Option<String>,
}

/// Params of `claudeEngine.saveAgent` (creates or overwrites the `.md` file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SaveClaudeAgentParams {
    /// Project (required for the project scope).
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// `user` or `project`.
    pub scope: ClaudeAgentScope,
    /// Name (`[a-z0-9-]`, file name `<name>.md`).
    pub name: String,
    /// Description.
    pub description: String,
    /// Tools (empty = all).
    #[serde(default)]
    pub tools: Vec<String>,
    /// Model alias.
    #[serde(default)]
    pub model: Option<String>,
    /// System prompt.
    pub prompt: String,
    /// The user confirmed writing the file (required).
    pub confirmed: bool,
}

/// Params of `claudeEngine.deleteAgent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeleteClaudeAgentParams {
    /// Project (required for the project scope).
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// `user` or `project`.
    pub scope: ClaudeAgentScope,
    /// Name.
    pub name: String,
    /// The user confirmed deleting the file (required).
    pub confirmed: bool,
}

/// Result of `claudeEngine.saveAgent` / `claudeEngine.deleteAgent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeAgentFileResult {
    /// The file written / removed.
    pub path: String,
    /// The agent (save only).
    #[serde(default)]
    pub agent: Option<ClaudeAgentDef>,
}
