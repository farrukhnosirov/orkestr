//! `lsp.*` method markers and policies (moved out of `orkestr-protocol`,
//! Orkestr 2.0 stage 3; types: `orkestr_protocol::methods::lsp`).
//! Language servers are host processes: the whole area is local-only.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::lsp::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `lsp.servers` — known servers and live sessions.
    Servers, "lsp.servers", LspServersParams, LspServersResult
);
rpc_method!(
    /// `lsp.start` — start a server for a project (approval on first use).
    Start, "lsp.start", LspStartParams, LspStartResult
);
rpc_method!(
    /// `lsp.send` — forward one message to the server.
    Send, "lsp.send", LspSendParams, Empty
);
rpc_method!(
    /// `lsp.stop` — stop a session.
    Stop, "lsp.stop", LspSessionParams, Empty
);
rpc_method!(
    /// `lsp.revoke` — forget the approvals of a server.
    Revoke, "lsp.revoke", LspRevokeParams, Empty
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Servers>(MethodPolicy::local()),
        ModuleMethod::of::<Start>(MethodPolicy::local()),
        ModuleMethod::of::<Send>(MethodPolicy::local()),
        ModuleMethod::of::<Stop>(MethodPolicy::local()),
        ModuleMethod::of::<Revoke>(MethodPolicy::local()),
    ]
}
