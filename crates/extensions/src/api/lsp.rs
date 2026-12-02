//! Wire types of `lsp.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::lsp` and are
//! re-exported here).

use orkestr_domain::{ApprovalId, LspSessionId, ProjectId};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::lsp::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where a language server binary was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum LspServerSource {
    /// Bundled in an installed extension.
    Extension {
        /// Extension id.
        #[serde(rename = "extensionId")]
        extension_id: String,
    },
    /// Found on `PATH`.
    Path,
}

/// A language server Orkestr knows how to launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspServerInfo {
    /// Recipe id (`rust-analyzer`, `pyright`, `typescript`, …).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Monaco / VS Code language ids it serves.
    pub languages: Vec<String>,
    /// Whether a runnable binary was found.
    pub available: bool,
    /// Where it was found.
    pub source: Option<LspServerSource>,
    /// Resolved command line (display only).
    pub command: Option<String>,
    /// Whether the user already approved running exactly this command.
    pub trusted: bool,
    /// How to install it (shell command or extension id), for the UI.
    pub install_hint: String,
}

/// `lsp.servers` params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspServersParams {
    /// Re-scan `PATH` and extensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refresh: Option<bool>,
}

/// `lsp.servers` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspServersResult {
    /// Known servers.
    pub servers: Vec<LspServerInfo>,
    /// Live sessions.
    pub sessions: Vec<LspSessionInfo>,
}

/// `lsp.start` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspStartParams {
    /// Project (its root folder is the server's workspace and cwd).
    pub project_id: ProjectId,
    /// Recipe id.
    pub server_id: String,
    /// The approved approval from a previous `approval_required` answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub approval_id: Option<ApprovalId>,
}

/// `lsp.start` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspStartResult {
    /// The new session.
    pub session: LspSessionInfo,
}

/// `lsp.send` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspSendParams {
    /// Session.
    pub session_id: LspSessionId,
    /// One JSON-RPC 2.0 message (request, response or notification), serialized.
    pub message: String,
}

/// `lsp.stop` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspSessionParams {
    /// Session.
    pub session_id: LspSessionId,
}

/// `lsp.revoke` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspRevokeParams {
    /// Recipe id whose remembered approvals are forgotten.
    pub server_id: String,
}
