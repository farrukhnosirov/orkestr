//! `computer.cursor*` method markers and policies (types: `orkestr_computer::api::cursor`).
//! Cursor capture mode is part of the local-only `computer` area (ADR-0050).

#[allow(clippy::wildcard_imports)]
pub use orkestr_computer::api::cursor::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Cursor mode status, backends and settings.
    CursorStatusMethod, "computer.cursorStatus", Empty, CursorStatus);
rpc_method!(/// Starts a cursor capture session.
    CursorStart, "computer.cursorStart", CursorStartParams, CursorStartResult);
rpc_method!(/// Stops the session and hands control back.
    CursorStop, "computer.cursorStop", Empty, CursorStatus);
rpc_method!(/// Pauses the session (input returns to the user).
    CursorPause, "computer.cursorPause", Empty, CursorStatus);
rpc_method!(/// Resumes a paused session.
    CursorResume, "computer.cursorResume", Empty, CursorStatus);
rpc_method!(/// Answers the model's question.
    CursorAnswer, "computer.cursorAnswer", CursorAnswerParams, CursorStatus);
rpc_method!(/// Approves / rejects the pending risky step.
    CursorConfirm, "computer.cursorConfirm", CursorConfirmParams, CursorStatus);
rpc_method!(/// Grants / revokes the one-time privacy consent for a backend.
    CursorConsent, "computer.cursorConsent", CursorConsentParams, CursorStatus);
rpc_method!(/// Saves the cursor mode settings.
    CursorSetSettings, "computer.cursorSetSettings", CursorSetSettingsParams, CursorStatus);
rpc_method!(/// A session screenshot (local only, never persisted beyond the session).
    CursorScreenshot, "computer.cursorScreenshot", CursorShotParams, CursorShotResult);

/// Every `computer.cursor*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<CursorStatusMethod>(MethodPolicy::local()),
        ModuleMethod::of::<CursorStart>(MethodPolicy::local()),
        ModuleMethod::of::<CursorStop>(MethodPolicy::local()),
        ModuleMethod::of::<CursorPause>(MethodPolicy::local()),
        ModuleMethod::of::<CursorResume>(MethodPolicy::local()),
        ModuleMethod::of::<CursorAnswer>(MethodPolicy::local()),
        ModuleMethod::of::<CursorConfirm>(MethodPolicy::local()),
        ModuleMethod::of::<CursorConsent>(MethodPolicy::local()),
        ModuleMethod::of::<CursorSetSettings>(MethodPolicy::local()),
        ModuleMethod::of::<CursorScreenshot>(MethodPolicy::local()),
    ]
}
