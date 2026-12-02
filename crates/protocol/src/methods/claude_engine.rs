//! `claudeEngine.*` — Claude Code (the user's subscription, through the
//! official `claude` CLI) as Orkestr's engine: the auto-registered provider,
//! the one-click "use Claude Code for everything" routing, and Claude Code's
//! own sub-agents (built in + `.claude/agents/*.md`) as Orkestr agents.
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_mod_claude_code::api::claude_engine`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{AgentTemplateId, ProviderId};

/// Where a Claude Code agent is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClaudeAgentScope {
    /// Built into the CLI (reported by its `initialize` answer).
    BuiltIn,
    /// `~/.claude/agents/<name>.md`.
    User,
    /// `<project>/.claude/agents/<name>.md`.
    Project,
}

/// One Claude Code sub-agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeAgentDef {
    /// Name (`code-reviewer`), unique per scope.
    pub name: String,
    /// When Claude should use it.
    pub description: String,
    /// Allowed tools (empty = all tools of the session).
    #[serde(default)]
    pub tools: Vec<String>,
    /// Model alias (`sonnet`, `opus`, `haiku`, `inherit`).
    #[serde(default)]
    pub model: Option<String>,
    /// System prompt (the markdown body; empty for built-ins).
    #[serde(default)]
    pub prompt: String,
    /// Scope.
    pub scope: ClaudeAgentScope,
    /// Definition file (user / project scope).
    #[serde(default)]
    pub path: Option<String>,
    /// Orkestr template that spawns it (after `claudeEngine.agents`).
    #[serde(default)]
    pub template_id: Option<AgentTemplateId>,
}

/// State of the Claude Code engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeEngineStatus {
    /// The binary was found.
    pub installed: bool,
    /// The CLI reports a signed-in account.
    pub signed_in: bool,
    /// Subscription type (`max`, `pro`) when known.
    #[serde(default)]
    pub subscription: Option<String>,
    /// The registered provider (auto-registered once installed + signed in).
    #[serde(default)]
    pub provider_id: Option<ProviderId>,
    /// The AI Manager runs on Claude Code.
    pub manager_on_claude: bool,
    /// Agent roles routed to Claude Code (routing rules).
    pub roles_on_claude: u32,
    /// Why the provider could not be registered, if so.
    #[serde(default)]
    pub reason: Option<String>,
    /// The saved Claude Code model alias (`sonnet`, `opus`, `haiku`): the
    /// Manager's model when it runs on Claude Code, else the provider's
    /// default model. Survives restarts; the card's «Model» shows it.
    #[serde(default)]
    pub model: String,
}
