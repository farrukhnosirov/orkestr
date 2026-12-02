//! Core configuration.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orkestr_platform::Autostart;

use crate::error::CoreError;

/// What `settings.update { autostart: true }` registers to start at OS login (§12).
#[derive(Clone)]
pub struct AutostartConfig {
    /// Registration id (`[A-Za-z0-9._-]+`): HKCU Run value / LaunchAgent label / `.desktop` name.
    pub id: String,
    /// Executable; `None` → the current executable (desktop app or `orkestrd`).
    pub program: Option<PathBuf>,
    /// Arguments, e.g. `["--autostart"]` (desktop: start hidden in the tray).
    pub args: Vec<String>,
    /// Replaces the OS implementation (tests use `MemoryAutostart`).
    pub backend: Option<Arc<dyn Autostart>>,
}

impl Default for AutostartConfig {
    fn default() -> Self {
        Self { id: "dev.orkestr.orkestr".into(), program: None, args: Vec::new(), backend: None }
    }
}

impl std::fmt::Debug for AutostartConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutostartConfig")
            .field("id", &self.id)
            .field("program", &self.program)
            .field("args", &self.args)
            .field("custom_backend", &self.backend.is_some())
            .finish()
    }
}

/// Configuration for [`crate::start`].
#[derive(Debug, Clone)]
pub struct CoreConfig {
    /// Data directory. `None` → `ORKESTR_HOME` or the OS default.
    pub data_dir: Option<PathBuf>,
    /// Bind address. Must be loopback (contract §3: never bind 0.0.0.0).
    /// Default `127.0.0.1:0` (ephemeral port).
    pub bind_addr: SocketAddr,
    /// Fixed bearer token (tests). `None` → random 256-bit token.
    pub token: Option<String>,
    /// Write `<data_dir>/core.json` + `core.token` for discovery.
    pub write_discovery: bool,
    /// Event bus buffer size.
    pub event_capacity: usize,
    /// Secret value backend. Default: `ORKESTR_SECRET_BACKEND` (`auto`, `vault`,
    /// `vault-file`, `memory`) or `Auto` (OS keyring, encrypted vault fallback).
    pub secret_backend: orkestr_security::SecretBackendChoice,
    /// Autostart registration used by `settings.update`.
    pub autostart: AutostartConfig,
    /// Interval of the live resource sampler / `NodeStatus` heartbeat.
    pub node_sample_interval: Duration,
    /// Detect the node inventory (GPUs, runtimes, models) in the background
    /// this long after start so Settings/onboarding open instantly.
    /// `None` → detect lazily on the first `nodes.info`.
    pub node_info_prefetch_after: Option<Duration>,
    /// Register the user's Claude Code subscription as a provider in the
    /// background once the official CLI is found and signed in.
    pub claude_auto_register: bool,
    /// Installer seed of the module selection (`modules.default.json`, same
    /// format as `<config_dir>/modules.json`). Copied to the user's
    /// `modules.json` when that file does not exist yet.
    pub modules_seed: Option<PathBuf>,
    /// Module selection for this run only (not persisted; wins over
    /// `ORKESTR_MODULES` and `modules.json`). Test configs enable every module.
    pub modules_override: Option<ModulesOverride>,
    /// `false` (the product): [`crate::start`] returns as soon as the core
    /// serves and the enabled modules start in the background (`starting` in
    /// `modules.list`). `true` (tests): it returns after every enabled module
    /// started (or failed).
    pub wait_for_modules: bool,
    /// The host restarts the process on `system.restart` (`orkestrd`
    /// re-executes itself, [`crate::restart`]). Off for embedded hosts (the
    /// desktop restarts the whole app) and tests: the call answers `conflict`.
    pub restart_supported: bool,
    /// How long binding `bind_addr` is retried while the port is still in use
    /// (a restarted `orkestrd` binds the port its predecessor just released).
    pub bind_retry: Duration,
}

/// A run-time module selection ([`CoreConfig::modules_override`], `ORKESTR_MODULES`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModulesOverride {
    /// Every built-in module.
    All,
    /// Only these modules (plus the core and their requirements).
    Only(Vec<String>),
}

impl ModulesOverride {
    /// Parses `ORKESTR_MODULES`: `all`, or a comma-separated id list (empty
    /// → only the core). `None` for an unset / blank value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        if v.is_empty() {
            return None;
        }
        if v.eq_ignore_ascii_case("all") {
            return Some(Self::All);
        }
        if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("core") {
            return Some(Self::Only(Vec::new()));
        }
        Some(Self::Only(v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()))
    }
}

impl Default for CoreConfig {
    fn default() -> Self {
        Self {
            data_dir: None,
            bind_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            token: None,
            write_discovery: true,
            event_capacity: orkestr_events::DEFAULT_CAPACITY,
            secret_backend: std::env::var("ORKESTR_SECRET_BACKEND")
                .ok()
                .and_then(|v| orkestr_security::SecretBackendChoice::parse(&v))
                .unwrap_or_default(),
            autostart: AutostartConfig::default(),
            node_sample_interval: Duration::from_secs(2),
            node_info_prefetch_after: Some(Duration::from_secs(5)),
            claude_auto_register: true,
            modules_seed: None,
            modules_override: None,
            wait_for_modules: false,
            restart_supported: false,
            bind_retry: Duration::ZERO,
        }
    }
}

impl CoreConfig {
    /// Config rooted at a specific data dir (tests, portable installs).
    /// Every module is enabled for the run (tests rely on all areas) and
    /// [`crate::start`] returns once they started.
    #[must_use]
    pub fn with_data_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: Some(dir.into()),
            claude_auto_register: false,
            modules_override: Some(ModulesOverride::All),
            wait_for_modules: true,
            ..Self::default()
        }
    }

    /// Config for integration tests: rooted at `dir`, with an in-memory
    /// secret backend so tests never write to the real OS keyring.
    #[must_use]
    pub fn for_tests(dir: impl Into<PathBuf>) -> Self {
        Self {
            secret_backend: orkestr_security::SecretBackendChoice::Memory,
            claude_auto_register: false,
            ..Self::with_data_dir(dir)
        }
    }

    /// Validates security-relevant settings.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.bind_addr.ip().is_loopback() {
            return Err(CoreError::Config(format!(
                "refusing to bind {}: the core only listens on loopback (remote access goes through the gateway, §35)",
                self.bind_addr
            )));
        }
        if let Some(t) = &self.token {
            if t.len() < 32 {
                return Err(CoreError::Config("token must be at least 32 characters".into()));
            }
        }
        if self.node_sample_interval < Duration::from_millis(250) {
            return Err(CoreError::Config("node_sample_interval must be at least 250 ms".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_loopback_and_short_tokens() {
        let c = CoreConfig { bind_addr: "0.0.0.0:0".parse().unwrap(), ..CoreConfig::default() };
        assert!(c.validate().is_err());
        let c = CoreConfig { token: Some("short".into()), ..CoreConfig::default() };
        assert!(c.validate().is_err());
        CoreConfig::default().validate().unwrap();
        let c = CoreConfig { bind_addr: "[::1]:0".parse().unwrap(), ..CoreConfig::default() };
        c.validate().unwrap();
        let c = CoreConfig { node_sample_interval: Duration::from_millis(10), ..CoreConfig::default() };
        assert!(c.validate().is_err());
    }

    #[test]
    fn parses_the_modules_override() {
        assert_eq!(ModulesOverride::parse(""), None);
        assert_eq!(ModulesOverride::parse(" ALL "), Some(ModulesOverride::All));
        assert_eq!(ModulesOverride::parse("none"), Some(ModulesOverride::Only(vec![])));
        assert_eq!(
            ModulesOverride::parse("voice, codex,,"),
            Some(ModulesOverride::Only(vec!["voice".into(), "codex".into()]))
        );
    }
}
