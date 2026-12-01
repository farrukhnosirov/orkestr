//! `claudeEngine.*` method markers and policies (moved out of `orkestr-protocol`,
//! Orkestr 2.0 stage 3; types: `orkestr_protocol::methods::claude_engine`).
//! Re-points the providers and writes agent files: local-only.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::claude_engine::*;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `claudeEngine.status` — binary / login / provider / routing state.
    Status, "claudeEngine.status", ClaudeEngineStatusParams, ClaudeEngineStatus
);
rpc_method!(
    /// `claudeEngine.useForEverything` — Manager, every agent role, review,
    /// consensus and PM on Claude Code (previous models kept as fallbacks).
    UseForEverything, "claudeEngine.useForEverything", UseClaudeForEverythingParams, UseClaudeForEverythingResult
);
rpc_method!(
    /// `claudeEngine.setModel` — saves the Claude Code model: the provider's
    /// default, every Manager / routing rule already on Claude Code and the
    /// parallel engines' Claude model.
    SetModel, "claudeEngine.setModel", SetClaudeModelParams, ClaudeEngineStatus
);
rpc_method!(
    /// `claudeEngine.agents` — Claude Code's sub-agents, synced as templates.
    Agents, "claudeEngine.agents", ClaudeAgentsParams, ClaudeAgentsResult
);
rpc_method!(
    /// `claudeEngine.saveAgent` — writes `.claude/agents/<name>.md`.
    SaveAgent, "claudeEngine.saveAgent", SaveClaudeAgentParams, ClaudeAgentFileResult
);
rpc_method!(
    /// `claudeEngine.deleteAgent` — removes `.claude/agents/<name>.md`.
    DeleteAgent, "claudeEngine.deleteAgent", DeleteClaudeAgentParams, ClaudeAgentFileResult
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Status>(MethodPolicy::local()),
        ModuleMethod::of::<UseForEverything>(MethodPolicy::local()),
        ModuleMethod::of::<SetModel>(MethodPolicy::local()),
        ModuleMethod::of::<Agents>(MethodPolicy::local()),
        ModuleMethod::of::<SaveAgent>(MethodPolicy::local()),
        ModuleMethod::of::<DeleteAgent>(MethodPolicy::local()),
    ]
}
