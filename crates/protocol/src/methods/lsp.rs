//! `lsp.*` — language servers for the Code panel (ADR-0025).
//!
//! The core spawns a language server per editor client and project as a
//! child process (stdio JSON-RPC with `Content-Length` framing) and proxies
//! raw LSP messages:
//!
//! * client → server: `lsp.send { sessionId, message }` (one JSON-RPC message);
//! * server → client: ephemeral `LspMessage` events on the topic `lsp:<sessionId>`.
//!
//! Running a language server executes third-party code, so the first start
//! of a server (per resolved program + arguments + binary hash) needs a user
//! approval: `lsp.start` fails with `approval_required` and an `approvalId`;
//! after the user approved it (`approvals.resolve`), `lsp.start` is called
//! again with that `approvalId` and the decision is remembered. A crashed
//! server is restarted with exponential backoff (`LspStatus` events, the
//! client re-initializes on `running` after `restarting`). Servers are
//! killed on `lsp.stop`, project deletion, emergency stop, core shutdown and
//! after 10 minutes without client traffic.
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_extensions::api::lsp`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{LspSessionId, ProjectId};

/// Lifecycle of a language server session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LspState {
    /// Process starting.
    Starting,
    /// Running; the client may (re-)initialize.
    Running,
    /// Crashed; waiting for the backoff before a restart.
    Restarting,
    /// Stopped by request.
    Stopped,
    /// Gave up (too many crashes or spawn failure).
    Failed,
}

/// A running (or recently finished) language server session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspSessionInfo {
    /// Session id (subscribe to `lsp:<sessionId>`).
    pub session_id: LspSessionId,
    /// Recipe id.
    pub server_id: String,
    /// Project.
    pub project_id: ProjectId,
    /// `file://` URI of the project root (the workspace folder to initialize with).
    pub root_uri: String,
    /// State.
    pub state: LspState,
    /// Restarts after crashes so far.
    pub restarts: u32,
    /// Process id while running.
    pub pid: Option<u32>,
    /// Last error (spawn failure, exit status, stderr tail).
    pub error: Option<String>,
}

/// `LspMessage` event payload (ephemeral, topic `lsp:<sessionId>` only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspMessagePayload {
    /// Session.
    pub session_id: LspSessionId,
    /// One JSON-RPC message from the server, serialized.
    pub message: String,
}

/// `LspStatus` event payload (ephemeral).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LspStatusPayload {
    /// Session state.
    pub session: LspSessionInfo,
}
