//! `voice.*` — wire types shared with the event bus (`VoiceCommand`).
//!
//! The module's other param / result types live in `orkestr-voice` (`orkestr_voice::api`),
//! its method markers, policies and handlers in `orkestr-mod-voice`
//! (`crates/modules/`, Orkestr 2.0 stage 3). Event payloads stay in the
//! protocol so `EventKind` can name them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How a voice command was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum VoiceCommandSource {
    /// Push-to-talk hotkey or HUD mic button.
    PushToTalk,
    /// Local wake word.
    WakeWord,
    /// Typed into the voice HUD.
    Typed,
}
