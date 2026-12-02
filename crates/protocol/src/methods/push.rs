//! `push.*` — Web Push subscriptions (Phase 4, ADR-0036). Payloads are
//! encrypted in the core (RFC 8291) and delivered by the gateway (VAPID).
//!
//! Subscriptions are stored by the core; notifications are triggered by
//! contract events (`orkestr-core::remote::push`).
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_mod_remote::api` (with the `push.*` markers);
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Push delivery transport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PushTransport {
    /// Web Push (RFC 8291 / VAPID), the Phase 4 default.
    #[default]
    WebPush,
    /// Firebase Cloud Messaging HTTP v1 (Android).
    Fcm,
    /// Apple Push Notification service (iOS).
    Apns,
}
