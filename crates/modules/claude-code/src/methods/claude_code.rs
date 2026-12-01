//! `claudeCode.*` method markers and policies (moved out of `orkestr-protocol`,
//! Orkestr 2.0 stage 3). The types stay in `orkestr_protocol::methods::claude_code`:
//! `orkestr-providers` (core) runs the sessions and the events carry them.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::claude_code::*;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `claudeCode.rewind` — rolls the conversation (and optionally the files) back to before a user message.
    Rewind, "claudeCode.rewind", ClaudeRewindParams, ClaudeRewindResult
);
rpc_method!(
    /// `claudeCode.status` — binary, login state and live sessions.
    Status, "claudeCode.status", ClaudeStatusParams, ClaudeCodeStatus
);
rpc_method!(
    /// `claudeCode.sessions` — live sessions + past conversations of a project.
    Sessions, "claudeCode.sessions", ClaudeSessionsParams, ClaudeSessionsResult
);
rpc_method!(
    /// `claudeCode.start` — starts a chat session (new or resumed).
    Start, "claudeCode.start", ClaudeStartParams, ClaudeStartResult
);
rpc_method!(
    /// `claudeCode.send` — sends a user message.
    Send, "claudeCode.send", ClaudeSendParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.interrupt` — interrupts the current turn (Esc).
    Interrupt, "claudeCode.interrupt", ClaudeSessionParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.setMode` — changes the permission mode.
    SetMode, "claudeCode.setMode", ClaudeSetModeParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.setModel` — changes the model.
    SetModel, "claudeCode.setModel", ClaudeSetModelParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.respondPermission` — answers a permission request.
    RespondPermission, "claudeCode.respondPermission", ClaudeRespondPermissionParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.stop` — ends the session (kills the process tree).
    Stop, "claudeCode.stop", ClaudeSessionParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.loginInTerminal` — opens a terminal running `claude auth login`.
    LoginInTerminal, "claudeCode.loginInTerminal", ClaudeLoginParams, ClaudeLoginResult
);
rpc_method!(
    /// `claudeCode.setBinaryPath` — pins (or clears) the binary path.
    SetBinaryPath, "claudeCode.setBinaryPath", ClaudeSetBinaryPathParams, ClaudeCodeStatus
);
rpc_method!(
    /// `claudeCode.transcript` — messages of a past conversation.
    Transcript, "claudeCode.transcript", ClaudeTranscriptParams, ClaudeTranscriptResult
);
rpc_method!(
    /// `claudeCode.capabilities` — models / commands / account of a live session (UI re-attach).
    Capabilities, "claudeCode.capabilities", ClaudeSessionParams, ClaudeCapabilitiesResult
);
rpc_method!(
    /// `claudeCode.usage` — plan limits: session (5 h) and weekly windows.
    Usage, "claudeCode.usage", ClaudeUsageParams, ClaudePlanUsage
);
rpc_method!(
    /// `claudeCode.contextUsage` — context window usage of a session.
    ContextUsage, "claudeCode.contextUsage", ClaudeSessionParams, ClaudeContextUsage
);
rpc_method!(
    /// `claudeCode.mcpStatus` — MCP servers of a session.
    McpStatus, "claudeCode.mcpStatus", ClaudeSessionParams, ClaudeMcpStatusResult
);
rpc_method!(
    /// `claudeCode.setThinking` — extended thinking on / off.
    SetThinking, "claudeCode.setThinking", ClaudeSetThinkingParams, ClaudeSessionInfo
);
rpc_method!(
    /// `claudeCode.setChatMeta` — renames / pins / hides a conversation in Orkestr's list.
    SetChatMeta, "claudeCode.setChatMeta", ClaudeSetChatMetaParams, ClaudeChatMeta
);
rpc_method!(
    /// `claudeCode.openInTerminal` — the interactive `claude` (optionally `--resume <id>`) in an Orkestr terminal.
    OpenInTerminal, "claudeCode.openInTerminal", ClaudeOpenInTerminalParams, ClaudeLoginResult
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Rewind>(verb_default("claudeCode.rewind")),
        ModuleMethod::of::<Status>(verb_default("claudeCode.status")),
        ModuleMethod::of::<Sessions>(verb_default("claudeCode.sessions")),
        ModuleMethod::of::<Start>(MethodPolicy::expensive()),
        ModuleMethod::of::<Send>(MethodPolicy::expensive()),
        ModuleMethod::of::<Interrupt>(MethodPolicy::emergency()),
        ModuleMethod::of::<SetMode>(verb_default("claudeCode.setMode")),
        ModuleMethod::of::<SetModel>(verb_default("claudeCode.setModel")),
        ModuleMethod::of::<RespondPermission>(verb_default("claudeCode.respondPermission")),
        ModuleMethod::of::<Stop>(MethodPolicy::emergency()),
        ModuleMethod::of::<LoginInTerminal>(MethodPolicy::local()),
        ModuleMethod::of::<SetBinaryPath>(MethodPolicy::local()),
        ModuleMethod::of::<Transcript>(verb_default("claudeCode.transcript")),
        ModuleMethod::of::<Capabilities>(verb_default("claudeCode.capabilities")),
        ModuleMethod::of::<Usage>(verb_default("claudeCode.usage")),
        ModuleMethod::of::<ContextUsage>(verb_default("claudeCode.contextUsage")),
        ModuleMethod::of::<McpStatus>(verb_default("claudeCode.mcpStatus")),
        ModuleMethod::of::<SetThinking>(verb_default("claudeCode.setThinking")),
        ModuleMethod::of::<SetChatMeta>(verb_default("claudeCode.setChatMeta")),
        ModuleMethod::of::<OpenInTerminal>(MethodPolicy::local()),
    ]
}
