//! Wire types of `claude_code.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::claude_code` and are
//! re-exported here).

use orkestr_domain::{ClaudeSessionId, ProjectId};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::claude_code::*;
use orkestr_protocol::methods::terminal::TerminalSession;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `claudeCode.status` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeStatusParams {
    /// Re-run discovery and `claude auth status` instead of using the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `claudeCode.sessions` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSessionsParams {
    /// Project.
    pub project_id: ProjectId,
    /// Directory whose history to list (default: the project root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
}

/// `claudeCode.sessions` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSessionsResult {
    /// Live sessions of the project.
    pub live: Vec<ClaudeSessionInfo>,
    /// Past conversations, newest first.
    pub history: Vec<ClaudeHistoryEntry>,
    /// Orkestr's own labels of conversations (rename / pin / hide), any folder.
    #[serde(default)]
    pub meta: Vec<ClaudeChatMeta>,
}

/// `claudeCode.start` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeStartParams {
    /// Project.
    pub project_id: ProjectId,
    /// Working directory: the project root (default), a folder inside it or one of its worktrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
    /// Model alias (`sonnet`, `opus`, `haiku`, …) or id; default = the CLI's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// Initial permission mode (default `default`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub permission_mode: Option<ClaudePermissionMode>,
    /// Required (`true`) to start in `bypassPermissions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub confirm_bypass: Option<bool>,
    /// Conversation to resume (`claudeSessionId` from `claudeCode.sessions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub resume: Option<String>,
    /// Extra folders Claude may read and edit (`--add-dir`; inside the project or its worktrees).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub add_dirs: Option<Vec<String>>,
    /// Model used when the main one is overloaded (`--fallback-model`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fallback_model: Option<String>,
}

/// `claudeCode.start` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeStartResult {
    /// The new session.
    pub session: ClaudeSessionInfo,
    /// Earlier messages of a resumed conversation (from its transcript).
    pub history: Vec<ClaudeCodeEvent>,
}

/// `claudeCode.send` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSendParams {
    /// Session.
    pub session_id: ClaudeSessionId,
    /// The user's message (slash commands such as `/compact` pass through).
    pub text: String,
    /// Images sent with the message (pasted / attached).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub images: Option<Vec<ClaudeImage>>,
}

/// An image attached to a message (base64, at most 5 MB decoded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeImage {
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`.
    pub media_type: String,
    /// Base64 data (no `data:` prefix).
    pub data: String,
}

/// Params addressing one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSessionParams {
    /// Session.
    pub session_id: ClaudeSessionId,
}

/// `claudeCode.setMode` params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSetModeParams {
    /// Session.
    pub session_id: ClaudeSessionId,
    /// New mode.
    pub mode: ClaudePermissionMode,
    /// Required (`true`) for `bypassPermissions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub confirm_bypass: Option<bool>,
}

/// `claudeCode.setModel` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSetModelParams {
    /// Session.
    pub session_id: ClaudeSessionId,
    /// Model alias or id (`default` = the CLI's default).
    pub model: String,
}

/// `claudeCode.respondPermission` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeRespondPermissionParams {
    /// Session.
    pub session_id: ClaudeSessionId,
    /// `requestId` of the `permissionRequest` event.
    pub request_id: String,
    /// Decision.
    pub decision: ClaudePermissionDecision,
    /// Optional note sent to Claude with a denial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
}

/// `claudeCode.loginInTerminal` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeLoginParams {
    /// Project whose terminal list shows the login terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
}

/// `claudeCode.loginInTerminal` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeLoginResult {
    /// The terminal running `claude auth login`.
    pub terminal: TerminalSession,
}

/// `claudeCode.setBinaryPath` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSetBinaryPathParams {
    /// Absolute path of a `claude` binary; `null` / empty = automatic discovery.
    #[serde(default)]
    pub path: Option<String>,
}

/// `claudeCode.transcript` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeTranscriptParams {
    /// Project.
    pub project_id: ProjectId,
    /// The CLI's conversation id.
    pub claude_session_id: String,
    /// Directory the conversation ran in (default: the project root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
}

/// `claudeCode.transcript` result.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeTranscriptResult {
    /// Messages, oldest first (capped; hidden reasoning is never included).
    pub events: Vec<ClaudeCodeEvent>,
    /// Whether older messages were left out.
    pub truncated: bool,
}

/// `claudeCode.usage` params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeUsageParams {
    /// Ask this live session's process (cheaper than a probe process).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session_id: Option<ClaudeSessionId>,
    /// Ignore the cache (about a minute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `claudeCode.mcpStatus` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeMcpStatusResult {
    /// Servers.
    pub servers: Vec<ClaudeMcpServer>,
}

/// `claudeCode.setThinking` params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSetThinkingParams {
    /// Session.
    pub session_id: ClaudeSessionId,
    /// Extended thinking on / off.
    pub enabled: bool,
}

/// Orkestr's label of a conversation (never written to Claude's files).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeChatMeta {
    /// The CLI's conversation id.
    pub claude_session_id: String,
    /// Custom title.
    pub title: Option<String>,
    /// Pinned to the top of the list.
    pub pinned: bool,
    /// Removed from the list (the transcript stays on disk).
    pub hidden: bool,
}

/// `claudeCode.setChatMeta` params (fields left out stay unchanged).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeSetChatMetaParams {
    /// The CLI's conversation id.
    pub claude_session_id: String,
    /// New title (empty = back to the automatic one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Pin / unpin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pinned: Option<bool>,
    /// Hide / show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hidden: Option<bool>,
}

/// `claudeCode.capabilities` result.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeCapabilitiesResult {
    /// The session's last `capabilities` event (models, commands, account), once the CLI answered.
    pub event: Option<ClaudeCodeEvent>,
}

/// `claudeCode.openInTerminal` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeOpenInTerminalParams {
    /// Project.
    pub project_id: ProjectId,
    /// Conversation to continue (`claude --resume <id>`); none = a new interactive session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub claude_session_id: Option<String>,
    /// Folder (default: the project root).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
}

/// `claudeCode.rewind` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeRewindParams {
    /// Session (must be idle).
    pub session_id: ClaudeSessionId,
    /// Which user message to rewind to, counted from the newest (0 = the
    /// last one); the conversation keeps everything before it.
    pub turns_from_end: u32,
    /// The message's text (checked against the transcript).
    pub text: String,
    /// Also restore the files Claude changed since that message (the CLI's
    /// file checkpoints).
    #[serde(default)]
    pub restore_files: bool,
}

/// `claudeCode.rewind` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClaudeRewindResult {
    /// The restarted session.
    pub session: ClaudeSessionInfo,
    /// The rewound message's text (back into the composer).
    pub text: String,
    /// Files restored (when `restoreFiles`).
    pub files_changed: Vec<String>,
}
