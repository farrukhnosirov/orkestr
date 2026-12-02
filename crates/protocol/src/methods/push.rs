//! `push.*` — Web Push subscriptions (Phase 4, ADR-0036). Payloads are
//! encrypted in the core (RFC 8291) and delivered by the gateway (VAPID).
//!
//! Subscriptions are stored by the core; notifications are triggered by
//! contract events (`orkestr-core::remote::push`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{method, Empty};

/// Result of `push.vapidKey`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushVapidKey {
    /// VAPID application server public key (SEC1 uncompressed, base64url).
    pub public_key: String,
}

/// Params of `push.subscribe` (a browser `PushSubscription`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushSubscribeParams {
    /// Push service endpoint.
    pub endpoint: String,
    /// UA public key `p256dh` (base64url).
    pub p256dh: String,
    /// UA auth secret (base64url).
    pub auth: String,
    /// Notification categories (`approval`, `taskCompleted`, …); `None` = all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub categories: Option<Vec<String>>,
}

/// Decrypted Web Push payload (remote-access.md §11), shown by the web
/// client's service worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushPayload {
    /// Payload version (1).
    pub v: u32,
    /// Source event id.
    pub event_id: String,
    /// Category (`approval`, `taskCompleted`, `taskBlocked`, `buildFailed`, `testFailed`, `budget`, `test`).
    pub category: String,
    /// Project scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<String>,
    /// RFC 3339 time.
    pub ts: String,
    /// Notification title.
    pub title: String,
    /// Notification body.
    pub body: String,
    /// The approval an `approval` push is about (the phone's Approve/Reject
    /// notification actions resolve it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub approval_id: Option<String>,
    /// Full action summary, shown only when the phone opted into a detailed
    /// lock screen (the payload is end-to-end encrypted either way).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
    /// Approving needs a biometric step-up (risk High/Critical): the phone
    /// opens the app for it instead of approving from the notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub step_up: Option<bool>,
}

/// Result of `push.subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushSubscription {
    /// Subscription id.
    pub id: String,
}

/// Params of `push.unsubscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushUnsubscribeParams {
    /// Push service endpoint.
    pub endpoint: String,
}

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

/// What a native notification shows on the lock screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PushLockScreen {
    /// Generic alert ("Action needed"); details only after unlock.
    #[default]
    Generic,
    /// Decrypted title/body (needs background decryption; ADR-0037).
    Detailed,
}

/// Params of `push.registerNative` (mobile FCM/APNs token, ADR-0037).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushRegisterNativeParams {
    /// `fcm` or `apns` (`webPush` is rejected; use `push.subscribe`).
    pub transport: PushTransport,
    /// FCM registration token / APNs device token.
    pub token: String,
    /// Payload key: 32 random bytes (AES-256-GCM), base64url.
    pub key: String,
    /// Notification categories; `None` = all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub categories: Option<Vec<String>>,
    /// Lock-screen privacy.
    pub lock_screen: PushLockScreen,
}

/// Result of `push.registerNative`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushNativeRegistration {
    /// Registration id.
    pub id: String,
    /// The gateway announced a sender for this transport.
    pub deliverable: bool,
}

/// Result of `push.test`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushTestResult {
    /// Messages handed to the gateway.
    pub sent: u32,
}

method!(
    /// `push.vapidKey`.
    VapidKey, "push.vapidKey", Empty, PushVapidKey
);
method!(
    /// `push.subscribe`.
    Subscribe, "push.subscribe", PushSubscribeParams, PushSubscription
);
method!(
    /// `push.unsubscribe`.
    Unsubscribe, "push.unsubscribe", PushUnsubscribeParams, Empty
);
method!(
    /// `push.registerNative`.
    RegisterNative, "push.registerNative", PushRegisterNativeParams, PushNativeRegistration
);
method!(
    /// `push.test`.
    Test, "push.test", Empty, PushTestResult
);
