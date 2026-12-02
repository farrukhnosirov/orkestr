//! Wire types of `remote.*` (moved out of `orkestr-protocol`; the event payloads
//! and what other crates share stay in `orkestr_protocol::methods::remote` and are
//! re-exported here).

use orkestr_domain::{DeviceId, ProjectId, Timestamp};
#[allow(clippy::wildcard_imports, unused_imports)]
pub use orkestr_protocol::methods::remote::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::Role;
use orkestr_protocol::rpc_method;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Params of `remote.enable`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteEnableParams {
    /// Gateway base URL (`https://…` or `http://127.0.0.1:8787`).
    pub gateway_url: String,
    /// One-time core enrollment token issued by the gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub enrollment_token: Option<String>,
}

/// Remote-access state (result of `remote.enable` / `disable` / `status`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteStatus {
    /// Remote access is enabled (tunnel is (re)dialed).
    pub enabled: bool,
    /// The tunnel is currently connected.
    pub connected: bool,
    /// Configured gateway URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub gateway_url: Option<String>,
    /// This core's id at the gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub core_id: Option<String>,
    /// Open remote sessions.
    pub sessions: u32,
    /// Core identity key fingerprint (`base64url(SHA-256(SEC1 public key))`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub core_key_fingerprint: Option<String>,
    /// Last tunnel error (for the settings UI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_error: Option<String>,
}

/// Result of `remote.revokeAllSessions`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteRevokeAllResult {
    /// Sessions closed.
    pub revoked: u32,
}

/// Params of `devices.startPairing` (all optional; `{}` pairs a device).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DevicePairingStartParams {
    /// `"node"`: a coordinator core will claim this pairing to enroll this
    /// core as a worker node (Phase 6). Absent for ordinary devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    /// Trust level offered to the coordinator (`kind: "node"`; the approval may override it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub trust_level: Option<orkestr_domain::TrustLevel>,
}

/// Result of `devices.startPairing`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DevicePairingStart {
    /// Pairing id.
    pub pairing_id: String,
    /// Short code the user types on the new device.
    pub code: String,
    /// Expiry.
    pub expires_at: Timestamp,
    /// This core's id at the gateway.
    #[serde(default)]
    pub core_id: String,
    /// Gateway URL the device signs in to.
    #[serde(default)]
    pub gateway_url: String,
    /// Fingerprint of the core identity key (pinned by the device).
    #[serde(default)]
    pub core_key_fingerprint: String,
    /// QR payload (`orkestr-pair:` + JSON of the fields above).
    #[serde(default)]
    pub qr: String,
}

/// A pairing claimed by a device, waiting for local approval (SAS comparison).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PendingPairing {
    /// Pairing id.
    pub pairing_id: String,
    /// Device id assigned by the core.
    pub device_id: DeviceId,
    /// Name the device reported.
    pub device_name: String,
    /// Platform the device reported (`web`, `android`, …).
    pub platform: String,
    /// 6-digit short authentication string shown on both screens.
    pub sas: String,
    /// When the claim arrived.
    pub claimed_at: Timestamp,
    /// `"node"` when a coordinator core claims the pairing to enroll this core
    /// as a worker node (Phase 6); absent for ordinary devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
}

/// A WebAuthn assertion used for step-up (all fields base64url).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StepUpAssertion {
    /// Credential id.
    pub credential_id: String,
    /// `authenticatorData`.
    pub authenticator_data: String,
    /// `clientDataJSON`.
    pub client_data_json: String,
    /// DER ECDSA signature.
    pub signature: String,
}

/// Params of `devices.approve`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceApproveParams {
    /// Pairing id from `devices.startPairing`.
    pub pairing_id: String,
    /// The user confirmed the SAS shown on both devices.
    pub sas_confirmed: bool,
    /// Granted role.
    pub role: Role,
    /// Allow remote terminal access.
    #[serde(default)]
    pub remote_terminal: bool,
    /// Restrict to these projects (`None` = all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_ids: Option<Vec<ProjectId>>,
    /// Trust level granted to a coordinator (`kind: "node"` pairings, Phase 6;
    /// default `restricted`). Ignored for ordinary devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub trust_level: Option<orkestr_domain::TrustLevel>,
}

/// Result of `devices.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceList {
    /// Devices.
    pub devices: Vec<DeviceInfo>,
    /// Claimed pairings waiting for `devices.approve`.
    #[serde(default)]
    pub pending: Vec<PendingPairing>,
}

/// Params of `devices.revoke`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceRevokeParams {
    /// Device to revoke.
    pub device_id: DeviceId,
}

/// Params of `devices.registerStepUp` (WebAuthn registration of a step-up key).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceRegisterStepUpParams {
    /// WebAuthn `PublicKeyCredential` (JSON form).
    pub credential: serde_json::Value,
}

rpc_method!(
    /// `remote.enable` (local only).
    Enable, "remote.enable", RemoteEnableParams, RemoteStatus
);

rpc_method!(
    /// `remote.disable` (kill switch).
    Disable, "remote.disable", Empty, RemoteStatus
);

rpc_method!(
    /// `remote.status`.
    Status, "remote.status", Empty, RemoteStatus
);

rpc_method!(
    /// `remote.revokeAllSessions`.
    RevokeAllSessions, "remote.revokeAllSessions", Empty, RemoteRevokeAllResult
);

rpc_method!(
    /// `devices.startPairing` (local only).
    DevicesStartPairing, "devices.startPairing", DevicePairingStartParams, DevicePairingStart
);

rpc_method!(
    /// `devices.approve` (local only).
    DevicesApprove, "devices.approve", DeviceApproveParams, DeviceInfo
);

rpc_method!(
    /// `devices.list`.
    DevicesList, "devices.list", Empty, DeviceList
);

rpc_method!(
    /// `devices.revoke`.
    DevicesRevoke, "devices.revoke", DeviceRevokeParams, Empty
);

rpc_method!(
    /// `devices.registerStepUp`.
    DevicesRegisterStepUp, "devices.registerStepUp", DeviceRegisterStepUpParams, Empty
);
