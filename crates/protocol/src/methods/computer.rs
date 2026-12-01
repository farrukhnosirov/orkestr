//! `computer.*` — wire types shared with the event bus (`ComputerCommand`).
//!
//! The module's other param / result types live in `orkestr-computer` (`orkestr_computer::api::computer`),
//! its method markers, policies and handlers in `orkestr-mod-computer`
//! (`crates/modules/`, Orkestr 2.0 stage 3). Event payloads stay in the
//! protocol so `EventKind` can name them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `ComputerCommand` event payload (no typed text, no clipboard content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ComputerCommandPayload {
    /// Run / pending / plan id.
    pub id: String,
    /// Command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command_id: Option<String>,
    /// Title.
    pub title: String,
    /// Outcome code (as [`HistoryEntry::outcome`], plus `TimerFired`).
    pub outcome: String,
    /// Message (timer reminders).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
}
