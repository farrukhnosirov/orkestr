//! `codex.*` and `engines.*` method markers and policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The types stay in
//! `orkestr_protocol::methods::codex`: `orkestr-providers` (core) runs the
//! app server and the events carry them.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::codex::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `codex.status` — binary, version, account, sign-in and live sessions.
    Status, "codex.status", CodexStatusParams, CodexStatus
);
rpc_method!(
    /// `codex.install` — installs / updates the official CLI with npm into Orkestr's tools folder.
    Install, "codex.install", CodexInstallParams, CodexInstallResult
);
rpc_method!(
    /// `codex.login` — starts the ChatGPT sign-in (browser or device code) through the CLI.
    Login, "codex.login", CodexLoginParams, CodexLoginState
);
rpc_method!(
    /// `codex.loginCancel` — cancels the sign-in in progress.
    LoginCancel, "codex.loginCancel", Empty, CodexStatus
);
rpc_method!(
    /// `codex.logout` — signs the CLI out (`account/logout`).
    Logout, "codex.logout", Empty, CodexStatus
);
rpc_method!(
    /// `codex.openInTerminal` — the interactive `codex` (or `codex login --device-auth`) in an Orkestr terminal.
    OpenInTerminal, "codex.openInTerminal", CodexOpenInTerminalParams, CodexTerminalResult
);
rpc_method!(
    /// `codex.limits` — ChatGPT plan usage windows.
    Limits, "codex.limits", CodexLimitsParams, CodexLimits
);
rpc_method!(
    /// `codex.models` — models and reasoning efforts.
    Models, "codex.models", CodexModelsParams, CodexModelsResult
);
rpc_method!(
    /// `codex.threads` — saved conversations + live sessions.
    Threads, "codex.threads", CodexThreadsParams, CodexThreadsResult
);
rpc_method!(
    /// `codex.transcript` — the items of a saved thread.
    Transcript, "codex.transcript", CodexTranscriptParams, CodexTranscriptResult
);
rpc_method!(
    /// `codex.start` — starts a panel session (new, resumed or forked thread).
    Start, "codex.start", CodexStartParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.send` — sends a user message (starts a turn).
    Send, "codex.send", CodexSendParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.interrupt` — interrupts the running turn.
    Interrupt, "codex.interrupt", CodexSessionParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.stop` — ends the session.
    Stop, "codex.stop", CodexSessionParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.compact` — compacts the thread's context (`/compact`).
    Compact, "codex.compact", CodexSessionParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.setOptions` — model / effort / approval mode from the next turn.
    SetOptions, "codex.setOptions", CodexSetOptionsParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.respondApproval` — answers an approval request.
    RespondApproval, "codex.respondApproval", CodexRespondApprovalParams, CodexSessionInfo
);
rpc_method!(
    /// `codex.templates` — Codex agents (built in + `~/.codex/prompts`) mirrored as templates.
    Templates, "codex.templates", CodexTemplatesParams, CodexTemplatesResult
);
rpc_method!(
    /// `engines.status` — both subscriptions and the parallel-engines configuration.
    EnginesStatusMethod, "engines.status", EnginesStatusParams, EnginesStatus
);
rpc_method!(
    /// `engines.setConfig` — saves the configuration and applies it to the Manager / routing.
    EnginesSetConfig, "engines.setConfig", EnginesConfig, EnginesStatus
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Status>(verb_default("codex.status")),
        ModuleMethod::of::<Install>(MethodPolicy::local()),
        ModuleMethod::of::<Login>(MethodPolicy::local()),
        ModuleMethod::of::<LoginCancel>(MethodPolicy::local()),
        ModuleMethod::of::<Logout>(MethodPolicy::local()),
        ModuleMethod::of::<OpenInTerminal>(MethodPolicy::local()),
        ModuleMethod::of::<Limits>(MethodPolicy::read()),
        ModuleMethod::of::<Models>(MethodPolicy::read()),
        ModuleMethod::of::<Threads>(MethodPolicy::read()),
        ModuleMethod::of::<Transcript>(MethodPolicy::read()),
        ModuleMethod::of::<Start>(MethodPolicy::expensive()),
        ModuleMethod::of::<Send>(MethodPolicy::expensive()),
        ModuleMethod::of::<Interrupt>(MethodPolicy::emergency()),
        ModuleMethod::of::<Stop>(MethodPolicy::emergency()),
        ModuleMethod::of::<Compact>(MethodPolicy::expensive()),
        ModuleMethod::of::<SetOptions>(verb_default("codex.setOptions")),
        ModuleMethod::of::<RespondApproval>(verb_default("codex.respondApproval")),
        ModuleMethod::of::<Templates>(verb_default("codex.templates")),
        ModuleMethod::of::<EnginesStatusMethod>(verb_default("engines.status")),
        ModuleMethod::of::<EnginesSetConfig>(MethodPolicy::local()),
    ]
}
