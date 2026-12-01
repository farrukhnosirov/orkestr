//! Wire types of the computer assistant (`computer.*`, `computer.cursor*`)
//! and of the Jarvis conversation (`jarvis.*`, whose template bank lives in
//! [`crate::dialog`]). Moved out of `orkestr-protocol` (Orkestr 2.0 stage 3):
//! the method markers and policies are in the module crates
//! (`orkestr-mod-computer`, `orkestr-mod-voice`); ts-rs still exports every
//! type to `packages/protocol/src/generated` under the same file name.
//! Event payloads (`ComputerCommandPayload`, `CursorEventPayload`,
//! `CursorState`, `JarvisDeltaPayload`) stay in the protocol and are
//! re-exported here.

pub mod computer;
pub mod cursor;
pub mod jarvis;
