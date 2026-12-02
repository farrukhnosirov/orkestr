//! `remote.*` and `devices.*` — remote access through the self-hosted gateway
//! (Phase 4, ADR-0030): enabling the tunnel, pairing devices, step-up keys.
//!
//! Step 0 skeleton: types are minimal and may be extended (additively) by the
//! remote-access package; handlers currently return `unimplementedFeature`.
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_remote::api` (with the `remote.*` / `devices.*` markers);
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{DeviceId, ProjectId, Timestamp};

use crate::policy::Role;

/// A remote caller as the core's router authorizes it (a paired device over
/// the E2E tunnel, Phase 4; or a coordinator core, Phase 6). Built by the
/// remote-access engine after a successful `e2e-v1` handshake; not a wire type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePrincipal {
    /// Paired device.
    pub device_id: DeviceId,
    /// Granted role.
    pub role: Role,
    /// Remote terminal access granted.
    pub remote_terminal: bool,
    /// Project restriction (empty = all projects).
    pub project_ids: Vec<ProjectId>,
    /// The peer is a coordinator core that enrolled this core as a worker node
    /// (Phase 6): may call the coordinator-only `node.*` / `jobs.offer|drain` methods.
    pub coordinator: bool,
    /// Trust level this worker granted the coordinator (Phase 6); `None` for devices.
    pub trust_level: Option<orkestr_domain::TrustLevel>,
}

/// Payload of `RemoteSessionOpened` / `RemoteSessionRevoked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteSessionPayload {
    /// Device.
    pub device_id: DeviceId,
    /// Tunnel stream id.
    pub stream_id: u32,
    /// Reason (for revocations).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// A paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceInfo {
    /// Device id.
    pub device_id: DeviceId,
    /// User-visible name.
    pub name: String,
    /// Role.
    pub role: Role,
    /// Remote terminal allowed.
    pub remote_terminal: bool,
    /// Project restriction (`None` = all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_ids: Option<Vec<ProjectId>>,
    /// Paired at.
    pub created_at: Timestamp,
    /// Last seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_seen_at: Option<Timestamp>,
    /// Revoked.
    pub revoked: bool,
    /// Platform reported at pairing.
    #[serde(default)]
    pub platform: String,
    /// A step-up (WebAuthn) credential is registered.
    #[serde(default)]
    pub step_up_registered: bool,
    /// Step-up credential kind (`webauthn` | `native`) when registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub step_up_kind: Option<String>,
    /// Trust level granted when this "device" is a coordinator core that
    /// enrolled this core as a worker node (Phase 6); absent for devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub trust_level: Option<orkestr_domain::TrustLevel>,
}

/// Payload of `DeviceAuthorized`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceAuthorizedPayload {
    /// The device record.
    pub device: DeviceInfo,
}

/// Payload of `DeviceRevoked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceRevokedPayload {
    /// Device.
    pub device_id: DeviceId,
}

/// Core ↔ gateway tunnel control frames (JSON text WebSocket messages on
/// `/v1/tunnel`; data frames are binary `sid_be32 ‖ bytes`). Not part of the
/// client RPC surface (no TS export).
pub mod tunnel {
    use serde::{Deserialize, Serialize};

    use crate::policy::Role;

    /// Domain separator of the tunnel hello signature:
    /// `Sign_CIK("orkestr-tunnel-v1" ‖ nonce)`.
    pub const HELLO_CONTEXT: &str = "orkestr-tunnel-v1";

    /// Gateway → core.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "t", rename_all = "camelCase")]
    pub enum ToCore {
        /// First frame: nonce the core signs with its CIK.
        Challenge {
            /// 32 random bytes, base64url.
            nonce: String,
        },
        /// Identity accepted (and enrollment completed).
        #[serde(rename_all = "camelCase")]
        Welcome {
            /// Core id.
            core_id: String,
            /// Owning account.
            account_id: String,
            /// Bearer token for gateway HTTP APIs (only on enrollment).
            #[serde(default, skip_serializing_if = "Option::is_none")]
            core_token: Option<String>,
            /// WebAuthn RP id.
            rp_id: String,
            /// WebAuthn origins.
            origins: Vec<String>,
            /// Gateway VAPID public key (base64url SEC1) for Web Push, when configured.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            vapid_public_key: Option<String>,
            /// Native push transports the gateway can deliver (`fcm`, `apns`).
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            native_push: Vec<String>,
        },
        /// Fatal error; the gateway closes the tunnel.
        Error {
            /// Machine code (`unknown_core`, `bad_signature`, `bad_enrollment_token`, `superseded`).
            code: String,
            /// Text.
            message: String,
        },
        /// A client connected (`/v1/connect`); bytes for `sid` follow.
        #[serde(rename_all = "camelCase")]
        Open {
            /// Stream id.
            sid: u32,
            /// Client IP as seen by the gateway.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            client_ip: Option<String>,
        },
        /// The client went away.
        Close {
            /// Stream id.
            sid: u32,
        },
        /// A device claimed a pairing (remote-access.md §4.2).
        #[serde(rename_all = "camelCase")]
        PairingClaim {
            /// Pairing id.
            pairing_id: String,
            /// Device key, SEC1 base64url.
            device_pub_key: String,
            /// Device name.
            device_name: String,
            /// Platform.
            platform: String,
            /// `HMAC-SHA256(code, devicePub ‖ pairingId)`, base64url.
            code_mac: String,
        },
    }

    /// Core → gateway.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(tag = "t", rename_all = "camelCase")]
    pub enum ToGateway {
        /// Reply to `challenge`.
        #[serde(rename_all = "camelCase")]
        Hello {
            /// Core id (absent on first enrollment).
            #[serde(default, skip_serializing_if = "Option::is_none")]
            core_id: Option<String>,
            /// CIK public key, SEC1 base64url.
            cik_public: String,
            /// One-time enrollment token (first connection only).
            #[serde(default, skip_serializing_if = "Option::is_none")]
            enrollment_token: Option<String>,
            /// Core version.
            version: String,
            /// `["e2e-v1","push-v1"]`.
            capabilities: Vec<String>,
            /// `Sign_CIK(HELLO_CONTEXT ‖ nonce)`, P1363 base64url.
            sig: String,
        },
        /// Close a client stream.
        Close {
            /// Stream id.
            sid: u32,
            /// Reason.
            reason: String,
        },
        /// Answer to `pairingClaim`.
        #[serde(rename_all = "camelCase")]
        PairingAck {
            /// Pairing id.
            pairing_id: String,
            /// Claim accepted (waiting for local approval).
            ok: bool,
            /// Device id assigned by the core.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            device_id: Option<String>,
            /// Error code when `!ok`.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            error: Option<String>,
        },
        /// Final pairing decision.
        #[serde(rename_all = "camelCase")]
        PairingResult {
            /// Pairing id.
            pairing_id: String,
            /// `approved` | `rejected` | `expired`.
            status: String,
            /// Device id.
            device_id: String,
            /// Granted role.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            role: Option<Role>,
            /// `Sign_CIK(SHA-256("orkestr-pairing-v1" ‖ pairingId ‖ deviceId ‖ devicePub ‖ role))`.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            sig: Option<String>,
        },
        /// Registry mirror update.
        #[serde(rename_all = "camelCase")]
        DeviceAuthorized {
            /// Device id.
            device_id: String,
            /// Name.
            name: String,
            /// Device key.
            public_key: String,
            /// Role.
            role: Role,
        },
        /// Device revoked: drop its sessions and push subscriptions.
        #[serde(rename_all = "camelCase")]
        RevokeDevice {
            /// Device id.
            device_id: String,
        },
        /// Web Push delivery request (body already RFC 8291 encrypted).
        #[serde(rename_all = "camelCase")]
        Push {
            /// Target devices.
            device_ids: Vec<String>,
            /// Push endpoint.
            endpoint: String,
            /// `aes128gcm` body, base64url.
            body: String,
            /// `Topic`.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            collapse_key: Option<String>,
            /// `Urgency`.
            urgency: String,
            /// Delivery transport (`webPush` when absent; FCM/APNs: `endpoint` is the device token).
            #[serde(default)]
            transport: crate::methods::push::PushTransport,
        },
    }
}
