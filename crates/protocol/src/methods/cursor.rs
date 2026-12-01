//! `computer.cursor*` — wire types shared with the event bus (`ComputerCursor`).
//!
//! The module's other param / result types live in `orkestr-computer` (`orkestr_computer::api::cursor`),
//! its method markers, policies and handlers in `orkestr-mod-computer`
//! (`crates/modules/`, Orkestr 2.0 stage 3). Event payloads stay in the
//! protocol so `EventKind` can name them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Session state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum CursorState {
    /// Taking control (overlay, hooks, own windows aside).
    Starting,
    /// Capturing the screen.
    Observing,
    /// Waiting for the model.
    Thinking,
    /// Performing an action.
    Acting,
    /// Paused by the user (input is the user's).
    Paused,
    /// A risky step waits for a confirmation.
    AwaitingConfirmation,
    /// The model asked the user a question.
    AwaitingUser,
    /// Finished (the model said `done`).
    Done,
    /// Stopped (Esc, mouse, Stop, emergency, limit).
    Aborted,
    /// Failed (no model, repeated errors).
    Failed,
}

impl CursorState {
    /// Terminal state.
    #[must_use]
    pub fn is_final(self) -> bool {
        matches!(self, Self::Done | Self::Aborted | Self::Failed)
    }
}

/// `ComputerCursor` event payload (no screenshots, no typed text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CursorEventPayload {
    /// Session.
    pub session_id: String,
    /// `state`, `step`, `say`, `failover`, `confirm`, `question`, `finished`.
    pub event: String,
    /// State after the event.
    pub state: CursorState,
    /// Phrase for the Jarvis voice (already localized).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub say: Option<String>,
    /// Detail (backend switch, step summary…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
    /// Step count so far.
    pub steps: u32,
}
