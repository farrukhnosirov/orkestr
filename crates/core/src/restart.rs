//! Restart of a headless core (`system.restart`, Orkestr 2.1).
//!
//! A host that can bring its own process back (`orkestrd`) opts in with
//! [`crate::CoreConfig::restart_supported`]. The RPC answers, then asks the
//! host to stop ([`RestartControl::token`]); the host shuts the core down
//! gracefully, writes a **handoff** (port + token, a user-private file in
//! the data dir, [`write_handoff`]) and starts the same executable with the
//! same arguments and environment plus `ORKESTR_RESTART_HANDOFF=<old pid>`.
//! The new process takes the handoff ([`take_handoff`]) and serves on the
//! same port with the same token, so connected clients simply reconnect
//! (their reconnect / `events.replay` logic). Embedded hosts (the desktop
//! app restarts itself, `app_restart`) and tests leave it off: the call
//! then fails with `conflict`.

use std::path::PathBuf;
use std::time::Duration;

use orkestr_platform::Paths;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

/// Environment variable naming the pid of the process that wrote the handoff.
pub const HANDOFF_ENV: &str = "ORKESTR_RESTART_HANDOFF";

/// A handoff older than this is ignored (a stale file of a failed restart).
const HANDOFF_MAX_AGE: Duration = Duration::from_secs(120);

/// Restart request of one running core.
#[derive(Debug)]
pub struct RestartControl {
    supported: bool,
    requested: CancellationToken,
}

impl RestartControl {
    /// A control for a host that can (`supported`) or cannot restart the process.
    #[must_use]
    pub fn new(supported: bool) -> Self {
        Self { supported, requested: CancellationToken::new() }
    }

    /// Whether the host restarts the process on request.
    #[must_use]
    pub fn supported(&self) -> bool {
        self.supported
    }

    /// Asks the host to restart (idempotent).
    pub fn request(&self) {
        self.requested.cancel();
    }

    /// Whether a restart was requested.
    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.requested.is_cancelled()
    }

    /// Cancelled when a restart is requested (the host waits on it).
    #[must_use]
    pub fn token(&self) -> CancellationToken {
        self.requested.clone()
    }
}

/// What a restarting core hands to its successor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Handoff {
    /// Pid of the process that wrote it.
    pub pid: u32,
    /// Port the old process served on (the successor binds it again).
    pub port: u16,
    /// Bearer token of the old process (clients keep using it).
    pub token: String,
    /// When it was written (Unix ms).
    pub written_at_ms: i64,
}

fn handoff_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("restart-handoff.json")
}

/// Writes the handoff for the successor (user-private file, like `core.token`).
///
/// # Errors
/// The file cannot be written.
pub fn write_handoff(paths: &Paths, port: u16, token: &str) -> std::io::Result<()> {
    let handoff = Handoff {
        pid: std::process::id(),
        port,
        token: token.to_owned(),
        written_at_ms: chrono::Utc::now().timestamp_millis(),
    };
    let bytes = serde_json::to_vec(&handoff).map_err(std::io::Error::other)?;
    orkestr_platform::fs::write_private_file(&handoff_file(paths), &bytes).map_err(std::io::Error::other)
}

/// Takes the handoff of the process named by `from_pid` (the value of
/// [`HANDOFF_ENV`]): reads and deletes the file; `None` when there is none,
/// it is stale or another process wrote it. Any file found is deleted.
#[must_use]
pub fn take_handoff(paths: &Paths, from_pid: &str) -> Option<Handoff> {
    let path = handoff_file(paths);
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let handoff: Handoff = serde_json::from_slice(&bytes).ok()?;
    let age_ms = chrono::Utc::now().timestamp_millis() - handoff.written_at_ms;
    let fresh = (0..=HANDOFF_MAX_AGE.as_millis() as i64).contains(&age_ms);
    (fresh && from_pid.trim() == handoff.pid.to_string() && handoff.token.len() >= 32).then_some(handoff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_round_trip_is_single_use_and_checks_the_writer() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        paths.ensure().unwrap();
        let token = "a".repeat(64);
        write_handoff(&paths, 4242, &token).unwrap();
        assert!(take_handoff(&paths, "1").is_none(), "another writer's file is refused");
        assert!(!handoff_file(&paths).exists(), "and removed");
        write_handoff(&paths, 4242, &token).unwrap();
        let h = take_handoff(&paths, &std::process::id().to_string()).unwrap();
        assert_eq!((h.port, h.token.as_str()), (4242, token.as_str()));
        assert!(take_handoff(&paths, &std::process::id().to_string()).is_none(), "single use");
    }

    #[test]
    fn control_reports_requests() {
        let c = RestartControl::new(true);
        assert!(c.supported() && !c.is_requested());
        let t = c.token();
        c.request();
        assert!(c.is_requested() && t.is_cancelled());
        assert!(!RestartControl::new(false).supported());
    }
}
