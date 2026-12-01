//! `jarvis.*` — wire types shared with the event bus (`JarvisMessage`).
//!
//! The module's other param / result types live in `orkestr-computer` (`orkestr_computer::api::jarvis`),
//! its method markers, policies and handlers in `orkestr-mod-voice`
//! (`crates/modules/`, Orkestr 2.0 stage 3). Event payloads stay in the
//! protocol so `EventKind` can name them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `JarvisMessage` event payload: a streamed delta of a `jarvis.chat` reply
/// (ephemeral, global topic).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JarvisDeltaPayload {
    /// Reply id.
    pub message_id: String,
    /// Text delta (append to the previous ones).
    pub delta: String,
    /// The provider switched mid-answer (fallback): drop the text so far.
    #[serde(default)]
    pub reset: bool,
    /// True on the last delta.
    pub done: bool,
}
