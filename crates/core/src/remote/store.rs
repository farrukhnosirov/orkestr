//! Persistent remote-access state: `<data_dir>/remote/state.json` (config +
//! authoritative device registry) and `<data_dir>/remote/cik.key` (core
//! identity key, P-256 scalar, hex). Both files are written atomically and
//! restricted to the owner (0600 on Unix; per-user profile ACL on Windows).

use std::path::{Path, PathBuf};

use orkestr_domain::{DeviceId, ProjectId, Timestamp, TrustLevel};
use orkestr_protocol::methods::remote::DeviceInfo;
use orkestr_protocol::policy::Role;
use orkestr_security::webauthn::{Credential, RelyingParty};
use p256::ecdsa::SigningKey;
use serde::{Deserialize, Serialize};

/// A paired device (authoritative record, remote-access.md §4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
    /// Device id.
    pub device_id: DeviceId,
    /// Name.
    pub name: String,
    /// Platform.
    pub platform: String,
    /// Device key (SEC1 P-256, base64url).
    pub public_key: String,
    /// Role.
    pub role: Role,
    /// Remote terminal allowed.
    pub remote_terminal: bool,
    /// Project restriction.
    #[serde(default)]
    pub project_ids: Option<Vec<ProjectId>>,
    /// Paired at.
    pub created_at: Timestamp,
    /// Last handshake.
    #[serde(default)]
    pub last_seen_at: Option<Timestamp>,
    /// Revoked.
    #[serde(default)]
    pub revoked: bool,
    /// Step-up WebAuthn credential (registered over E2E).
    #[serde(default)]
    pub step_up: Option<Credential>,
    /// Kind of [`Self::step_up`] (WebAuthn passkey or native `orkestr-native-v1`).
    #[serde(default)]
    pub step_up_kind: StepUpKind,
    /// The peer is a coordinator core that enrolled this core as a worker
    /// node (`kind: "node"` pairing, Phase 6).
    #[serde(default)]
    pub coordinator: bool,
    /// Trust level granted to the coordinator (Phase 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_level: Option<TrustLevel>,
}

/// Kind of step-up credential (ADR-0038).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepUpKind {
    /// WebAuthn credential verified against the gateway relying party.
    #[default]
    WebAuthn,
    /// Native `orkestr-native-v1` credential verified against the per-device
    /// relying party `orkestr-native-stepup` / `orkestr-native:<deviceId>`.
    Native,
}

impl StepUpKind {
    /// Wire name (`DeviceInfo.stepUpKind`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebAuthn => "webauthn",
            Self::Native => "native",
        }
    }
}

impl DeviceRecord {
    /// Protocol view.
    #[must_use]
    pub fn info(&self) -> DeviceInfo {
        DeviceInfo {
            device_id: self.device_id,
            name: self.name.clone(),
            role: self.role,
            remote_terminal: self.remote_terminal,
            project_ids: self.project_ids.clone(),
            created_at: self.created_at,
            last_seen_at: self.last_seen_at,
            revoked: self.revoked,
            platform: self.platform.clone(),
            step_up_registered: self.step_up.is_some(),
            step_up_kind: self.step_up.as_ref().map(|_| self.step_up_kind.as_str().to_owned()),
            trust_level: if self.coordinator { self.trust_level } else { None },
        }
    }
}

/// Persisted state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteState {
    /// Kill switch: `false` ⇒ never dial.
    pub enabled: bool,
    /// Gateway base URL.
    pub gateway_url: Option<String>,
    /// Core id assigned by the gateway at enrollment.
    pub core_id: Option<String>,
    /// Account id at the gateway.
    pub account_id: Option<String>,
    /// Bearer token for gateway HTTP APIs (sync); never sent over E2E.
    pub core_token: Option<String>,
    /// One-time enrollment token waiting to be used on the next dial.
    pub enrollment_token: Option<String>,
    /// WebAuthn relying party of the gateway (for step-up verification).
    pub rp: Option<RelyingParty>,
    /// Devices.
    #[serde(default)]
    pub devices: Vec<DeviceRecord>,
    /// Gateway VAPID public key (Web Push), learned from the tunnel `welcome`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vapid_public_key: Option<String>,
    /// Native push transports the gateway announced in the last `welcome`
    /// (`fcm`, `apns`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native_push: Vec<String>,
}

/// File-backed store.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

/// Owner-only (0600 / current-user ACL), fsynced, atomic (temp + rename).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    orkestr_platform::fs::write_private_file(path, bytes).map_err(std::io::Error::other)
}

/// Keeps an unreadable file next to it (`<name>.corrupt-<time>`) before it
/// is replaced, so a damaged device registry or key can still be recovered.
fn keep_corrupt(path: &Path) {
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let backup = path.with_file_name(format!("{name}.corrupt-{stamp}"));
    match std::fs::read(path).and_then(|b| write_private(&backup, &b)) {
        Ok(()) => tracing::error!(backup = %backup.display(), "kept a copy of the unreadable remote-access file"),
        Err(e) => tracing::error!(error = %e, "could not keep a copy of the unreadable remote-access file"),
    }
}

impl Store {
    /// Store rooted at `dir` (created on first write).
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Loads the state (default when missing or unreadable; an unreadable
    /// file is kept as `state.json.corrupt-<time>` first, so the next save
    /// does not silently destroy the device registry).
    #[must_use]
    pub fn load(&self) -> RemoteState {
        let path = self.dir.join("state.json");
        match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::error!(error = %e, "remote state unreadable; starting disabled");
                keep_corrupt(&path);
                RemoteState::default()
            }),
            Err(_) => RemoteState::default(),
        }
    }

    /// Saves the state.
    ///
    /// # Errors
    /// I/O failure.
    pub fn save(&self, state: &RemoteState) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let bytes = serde_json::to_vec_pretty(state).map_err(std::io::Error::other)?;
        write_private(&self.dir.join("state.json"), &bytes)
    }

    /// Loads or creates the core identity key.
    ///
    /// # Errors
    /// I/O failure.
    pub fn load_or_create_cik(&self) -> std::io::Result<SigningKey> {
        let path = self.dir.join("cik.key");
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Some(k) = hex::decode(text.trim()).ok().and_then(|b| SigningKey::from_slice(&b).ok()) {
                return Ok(k);
            }
            tracing::warn!("core identity key unreadable; generating a new one (devices must re-pair)");
            keep_corrupt(&path);
        }
        let key = SigningKey::random(&mut rand_core06::OsRng);
        std::fs::create_dir_all(&self.dir)?;
        write_private(&path, hex::encode(key.to_bytes()).as_bytes())?;
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_and_key_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("remote"));
        assert_eq!(store.load(), RemoteState::default());
        let k1 = store.load_or_create_cik().unwrap();
        let k2 = store.load_or_create_cik().unwrap();
        assert_eq!(k1.to_bytes(), k2.to_bytes());
        let st = RemoteState { enabled: true, core_id: Some("c".into()), ..RemoteState::default() };
        store.save(&st).unwrap();
        assert_eq!(store.load(), st);
    }

    #[test]
    fn a_damaged_state_file_is_kept_before_it_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("remote");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("state.json"), b"{ not json").unwrap();
        let store = Store::new(root.clone());
        assert_eq!(store.load(), RemoteState::default());
        store.save(&RemoteState::default()).unwrap();
        let kept: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("state.json.corrupt-"))
            .collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(std::fs::read(root.join(&kept[0])).unwrap(), b"{ not json");
    }
}
