//! [`ModuleHost`]: install / uninstall / enable / disable / start / stop of
//! external modules, behind the [`ModuleHostService`] trait the core wires
//! to its `modules.*` RPC methods. Events go to a [`ModuleEventSink`] (the
//! core forwards them to its event bus); this crate does not depend on core.
//!
//! On-disk layout under [`ModuleHostConfig::modules_dir`]
//! (`<data_dir>/modules`):
//!
//! ```text
//! <id>/pkg/    package files (replaced atomically on update; read-only by convention)
//! <id>/pkg/ui/ UI files served to the module iframe (desktop `orkestr-module` scheme)
//! <id>/data/   the module's own writable data (kept across updates, removed on uninstall)
//! ```

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use orkestr_storage::Db;
use orkestr_trust::archive::Trust;
use orkestr_trust::TrustStore;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::error::{ModuleError, ModuleResult};
use crate::manifest::{ModuleManifest, UI_DIR};
use crate::package::{self, ModulePackage};
use crate::store::{InstalledModule, ModuleStore};
use crate::supervisor::{self, LaunchSpec, LogStream, Outcome, RestartPolicy, SupervisorEvent};
use crate::tokens::{ModuleGrant, TokenRegistry};

/// Env var: WebSocket RPC URL of the core.
pub const ENV_URL: &str = "ORKESTR_MODULE_URL";
/// Env var: scoped module token.
pub const ENV_TOKEN: &str = "ORKESTR_MODULE_TOKEN";
/// Env var: module id.
pub const ENV_ID: &str = "ORKESTR_MODULE_ID";
/// Env var: the module's writable data folder.
pub const ENV_DATA_DIR: &str = "ORKESTR_MODULE_DATA_DIR";
/// Log lines kept per module.
pub const MAX_LOG_LINES: usize = 500;

/// `<modules_dir>/<id>/pkg`.
#[must_use]
pub fn package_dir(modules_dir: &Path, id: &str) -> PathBuf {
    modules_dir.join(id).join("pkg")
}

/// `<modules_dir>/<id>/pkg/ui`.
#[must_use]
pub fn ui_dir(modules_dir: &Path, id: &str) -> PathBuf {
    package_dir(modules_dir, id).join(UI_DIR)
}

/// `<modules_dir>/<id>/data`.
#[must_use]
pub fn data_dir(modules_dir: &Path, id: &str) -> PathBuf {
    modules_dir.join(id).join("data")
}

/// Configuration.
#[derive(Debug, Clone)]
pub struct ModuleHostConfig {
    /// Root of installed modules (`<data_dir>/modules`).
    pub modules_dir: PathBuf,
    /// Version of the running Orkestr (checked against `manifest.orkestr`).
    pub app_version: semver::Version,
    /// Accept unsigned / untrusted packages (dev mode).
    pub dev: bool,
    /// Restart behaviour of backends.
    pub restart: RestartPolicy,
    /// Upper bound for `backend.memoryMb`.
    pub max_memory_mb: u32,
}

impl ModuleHostConfig {
    /// Defaults for `modules_dir` (dev mode from [`package::DEV_ENV`]).
    #[must_use]
    pub fn new(modules_dir: PathBuf, app_version: semver::Version) -> Self {
        Self {
            modules_dir,
            app_version,
            dev: package::dev_mode(),
            restart: RestartPolicy::default(),
            max_memory_mb: crate::manifest::MAX_BACKEND_MEMORY_MB,
        }
    }
}

/// Runtime state of a module's backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BackendState {
    /// The module has no backend (UI only).
    None,
    /// Not running (disabled, stopped or never started).
    Stopped,
    /// Process starting.
    Starting,
    /// Process running.
    Running,
    /// Crashed; restart scheduled.
    Restarting,
    /// Too many crashes; needs the user to enable it again.
    Quarantined,
}

/// Why the backend of an enabled module is stopped although nobody asked
/// for it (the UI explains it next to the Start button).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    /// Stopped by the emergency stop ("Stop All AI"); it does not restart by
    /// itself — the user starts it again.
    EmergencyStop,
}

/// What the UI shows for an installed external module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalModuleStatus {
    /// Install record (manifest, enabled, quarantine, signer).
    pub module: InstalledModule,
    /// Backend state.
    pub state: BackendState,
    /// Backend pid while running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pid: Option<u32>,
    /// Restarts since the last start request.
    pub restarts: u32,
    /// Last backend error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// Why the backend of this enabled module is stopped (cleared by the next start or stop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stop_reason: Option<StopReason>,
}

/// Result of [`ModuleHostService::inspect`]: what the install prompt shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ModulePreview {
    /// Manifest (with the requested permissions).
    pub manifest: ModuleManifest,
    /// Package sha256: pass it back to `install` to confirm exactly this package.
    pub sha256: String,
    /// Signed by a trusted publisher key.
    pub trusted: bool,
    /// Signer key id (`None` = unsigned).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_key_id: Option<String>,
    /// Signer fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_fingerprint: Option<String>,
    /// Version currently installed (this is an update).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub installed_version: Option<String>,
}

/// Events of the module host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ModuleHostEvent {
    /// Installed or updated.
    Installed {
        /// Module id.
        id: String,
        /// Version.
        version: String,
    },
    /// Removed.
    Uninstalled {
        /// Module id.
        id: String,
    },
    /// Enabled flag or backend state changed.
    StateChanged {
        /// Module id.
        id: String,
        /// Enabled by the user.
        enabled: bool,
        /// Backend state.
        state: BackendState,
        /// Last error.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
    /// Quarantined after repeated crashes.
    Quarantined {
        /// Module id.
        id: String,
        /// Reason.
        reason: String,
    },
    /// One backend output line.
    Log {
        /// Module id.
        id: String,
        /// Stream.
        stream: LogStream,
        /// Text.
        line: String,
    },
}

/// Receives [`ModuleHostEvent`]s (must not block).
pub trait ModuleEventSink: Send + Sync {
    /// Publishes one event.
    fn emit(&self, event: ModuleHostEvent);
}

/// A sink that drops everything.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopSink;

impl ModuleEventSink for NoopSink {
    fn emit(&self, _event: ModuleHostEvent) {}
}

/// The service the core exposes as `modules.*` for external modules.
#[async_trait]
pub trait ModuleHostService: Send + Sync {
    /// Every installed external module.
    async fn list(&self) -> ModuleResult<Vec<ExternalModuleStatus>>;
    /// Parses + verifies a package for the install prompt (nothing is written).
    async fn inspect(&self, bytes: Vec<u8>) -> ModuleResult<ModulePreview>;
    /// Installs / updates a package whose permissions the user accepted;
    /// `accepted_sha256` must be the [`ModulePreview::sha256`] they saw.
    /// A new module starts disabled; an update keeps the enabled flag.
    async fn install(&self, bytes: Vec<u8>, accepted_sha256: &str) -> ModuleResult<ExternalModuleStatus>;
    /// Stops and removes a module (package and data).
    async fn uninstall(&self, id: &str) -> ModuleResult<()>;
    /// Enables (clears quarantine) and starts the backend.
    async fn enable(&self, id: &str) -> ModuleResult<ExternalModuleStatus>;
    /// Stops the backend and disables the module.
    async fn disable(&self, id: &str) -> ModuleResult<ExternalModuleStatus>;
    /// Starts the backend of an enabled module (no-op when running).
    async fn start(&self, id: &str) -> ModuleResult<ExternalModuleStatus>;
    /// Stops the backend (stays enabled).
    async fn stop(&self, id: &str) -> ModuleResult<ExternalModuleStatus>;
}

#[derive(Debug, Clone, Default)]
struct Live {
    state: Option<BackendState>,
    pid: Option<u32>,
    restarts: u32,
    error: Option<String>,
    stop_reason: Option<StopReason>,
}

struct Running {
    cancel: CancellationToken,
    task: JoinHandle<()>,
    generation: u64,
}

struct Inner {
    cfg: ModuleHostConfig,
    store: ModuleStore,
    trust: TrustStore,
    tokens: TokenRegistry,
    sink: Arc<dyn ModuleEventSink>,
    core_url: RwLock<String>,
    live: RwLock<HashMap<String, Live>>,
    logs: RwLock<HashMap<String, VecDeque<(LogStream, String)>>>,
    running: tokio::sync::Mutex<HashMap<String, Running>>,
    ops: tokio::sync::Mutex<()>,
    generation: std::sync::atomic::AtomicU64,
}

/// The external module host. Cheap to clone.
#[derive(Clone)]
pub struct ModuleHost {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ModuleHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleHost").field("modules_dir", &self.inner.cfg.modules_dir).finish_non_exhaustive()
    }
}

impl ModuleHost {
    /// Host over a migrated database ([`crate::MIGRATIONS`] and the plugin
    /// migrations for the trust store), sharing the plugins' trust store.
    #[must_use]
    pub fn new(cfg: ModuleHostConfig, db: Db, trust: TrustStore, sink: Arc<dyn ModuleEventSink>) -> Self {
        Self {
            inner: Arc::new(Inner {
                cfg,
                store: ModuleStore::new(db),
                trust,
                tokens: TokenRegistry::new(),
                sink,
                core_url: RwLock::new(String::new()),
                live: RwLock::new(HashMap::new()),
                logs: RwLock::new(HashMap::new()),
                running: tokio::sync::Mutex::new(HashMap::new()),
                ops: tokio::sync::Mutex::new(()),
                generation: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    /// Sets the WebSocket RPC URL handed to backends (known once the server is bound).
    pub fn set_core_url(&self, url: impl Into<String>) {
        *self.inner.core_url.write() = url.into();
    }

    /// The token registry the RPC server checks module connections against.
    #[must_use]
    pub fn tokens(&self) -> &TokenRegistry {
        &self.inner.tokens
    }

    /// Configuration.
    #[must_use]
    pub fn config(&self) -> &ModuleHostConfig {
        &self.inner.cfg
    }

    /// One installed module.
    ///
    /// # Errors
    /// [`ModuleError::NotFound`] / storage.
    pub async fn get(&self, id: &str) -> ModuleResult<ExternalModuleStatus> {
        let m = self.installed(id).await?;
        Ok(self.status_of(m))
    }

    /// Last captured backend output lines of `id` (oldest first).
    #[must_use]
    pub fn logs(&self, id: &str) -> Vec<(LogStream, String)> {
        self.inner.logs.read().get(id).map(|l| l.iter().cloned().collect()).unwrap_or_default()
    }

    /// Appends a line to the module log (the core's `modules.log` for module
    /// connections) and emits it as [`ModuleHostEvent::Log`].
    pub fn append_log(&self, id: &str, stream: LogStream, line: impl Into<String>) {
        self.on_supervisor_event(id, SupervisorEvent::Log { stream, line: line.into() });
    }

    /// Ids of the backends currently supervised (running, starting or restarting).
    pub async fn running_ids(&self) -> Vec<String> {
        self.inner
            .running
            .lock()
            .await
            .iter()
            .filter(|(_, r)| !r.task.is_finished())
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Starts the backends of every enabled, non-quarantined module (core startup).
    ///
    /// # Errors
    /// Storage.
    pub async fn start_enabled(&self) -> ModuleResult<()> {
        for m in self.inner.store.list().await? {
            if m.enabled && m.quarantined.is_none() && m.manifest.backend.is_some() {
                if let Err(e) = self.spawn_backend(&m).await {
                    tracing::warn!(module = %m.manifest.id, error = %e, "module backend did not start");
                }
            }
        }
        Ok(())
    }

    /// Stops every backend (core shutdown).
    pub async fn shutdown(&self) {
        self.stop_all(None).await;
    }

    /// Stops every backend and records `reason` on each one that was running
    /// (emergency stop); returns their ids. The modules stay enabled.
    pub async fn stop_all(&self, reason: Option<StopReason>) -> Vec<String> {
        let all: Vec<(String, Running)> = self.inner.running.lock().await.drain().collect();
        let mut stopped = Vec::with_capacity(all.len());
        for (id, r) in all {
            self.inner.tokens.revoke(&id);
            let was_running = !r.task.is_finished();
            r.cancel.cancel();
            let _ = r.task.await;
            self.set_live(&id, |l| {
                l.state = Some(BackendState::Stopped);
                l.pid = None;
                if was_running {
                    l.stop_reason = reason;
                }
            });
            if was_running {
                stopped.push(id);
            }
        }
        stopped
    }

    async fn installed(&self, id: &str) -> ModuleResult<InstalledModule> {
        self.inner.store.get(id).await?.ok_or_else(|| ModuleError::NotFound(id.to_owned()))
    }

    fn status_of(&self, module: InstalledModule) -> ExternalModuleStatus {
        let live = self.inner.live.read().get(&module.manifest.id).cloned().unwrap_or_default();
        let state = if module.manifest.backend.is_none() {
            BackendState::None
        } else if !module.enabled {
            BackendState::Stopped
        } else if module.quarantined.is_some() {
            BackendState::Quarantined
        } else {
            live.state.unwrap_or(BackendState::Stopped)
        };
        let error = live.error.or_else(|| module.quarantined.clone());
        // A reason only explains a stopped backend of an enabled module.
        let stop_reason = live.stop_reason.filter(|_| state == BackendState::Stopped);
        ExternalModuleStatus { pid: live.pid, restarts: live.restarts, error, state, module, stop_reason }
    }

    fn set_live(&self, id: &str, f: impl FnOnce(&mut Live)) {
        f(self.inner.live.write().entry(id.to_owned()).or_default());
    }

    fn emit_state(&self, m: &InstalledModule) {
        let s = self.status_of(m.clone());
        self.inner.sink.emit(ModuleHostEvent::StateChanged {
            id: m.manifest.id.clone(),
            enabled: m.enabled,
            state: s.state,
            error: s.error,
        });
    }

    async fn check(&self, pkg: &ModulePackage) -> ModuleResult<(Trust, Option<InstalledModule>)> {
        if let Some(req) = &pkg.manifest.orkestr {
            let req = semver::VersionReq::parse(req).map_err(|e| ModuleError::Package(e.to_string()))?;
            if !req.matches(&self.inner.cfg.app_version) {
                return Err(ModuleError::Conflict(format!(
                    "the module needs Orkestr {req}; this is {}",
                    self.inner.cfg.app_version
                )));
            }
        }
        if let Some(b) = &pkg.manifest.backend {
            if b.memory_mb() > self.inner.cfg.max_memory_mb {
                return Err(ModuleError::Conflict(format!(
                    "the module asks for {} MiB (limit {} MiB)",
                    b.memory_mb(),
                    self.inner.cfg.max_memory_mb
                )));
            }
        }
        let trust = package::verify(pkg, &self.inner.trust, self.inner.cfg.dev).await?;
        let existing = self.inner.store.get(&pkg.manifest.id).await?;
        if let Some(old) = &existing {
            let (new_v, old_v) =
                (semver::Version::parse(&pkg.manifest.version), semver::Version::parse(&old.manifest.version));
            if let (Ok(n), Ok(o)) = (new_v, old_v) {
                if n < o {
                    return Err(ModuleError::Conflict(format!(
                        "version {n} is older than the installed {o} (uninstall first to downgrade)"
                    )));
                }
            }
            // An update may not silently switch publisher keys.
            if let (Some(old_key), Some(new)) = (&old.signer_key_id, trust.signer()) {
                if old.trusted && *old_key != new.key_id && !matches!(trust, Trust::Trusted(_)) {
                    return Err(ModuleError::Signature("the update is signed by a different, untrusted key".into()));
                }
            }
        }
        Ok((trust, existing))
    }

    fn resolve_launch(&self, m: &ModuleManifest, token: &str) -> ModuleResult<LaunchSpec> {
        let b = m.backend.as_ref().ok_or_else(|| ModuleError::Invalid(format!("{} has no backend", m.id)))?;
        let pkg_dir = package_dir(&self.inner.cfg.modules_dir, &m.id);
        let program = if b.command_is_packaged() {
            let p = b.command.split('/').fold(pkg_dir.clone(), |p, c| p.join(c));
            if !p.is_file() {
                return Err(ModuleError::Backend(format!("`{}` is missing from the module folder", b.command)));
            }
            p
        } else {
            orkestr_platform::process::which(&b.command)
                .ok_or_else(|| ModuleError::Backend(format!("`{}` was not found on PATH", b.command)))?
        };
        let data = data_dir(&self.inner.cfg.modules_dir, &m.id);
        std::fs::create_dir_all(&data)?;
        let url = self.inner.core_url.read().clone();
        Ok(LaunchSpec {
            program,
            args: b.args.clone(),
            cwd: pkg_dir,
            env: vec![
                (ENV_URL.to_owned(), url),
                (ENV_TOKEN.to_owned(), token.to_owned()),
                (ENV_ID.to_owned(), m.id.clone()),
                (ENV_DATA_DIR.to_owned(), data.display().to_string()),
            ],
            memory_bytes: Some(u64::from(b.memory_mb()) * 1024 * 1024),
        })
    }

    async fn spawn_backend(&self, m: &InstalledModule) -> ModuleResult<()> {
        let id = m.manifest.id.clone();
        let mut running = self.inner.running.lock().await;
        if running.get(&id).is_some_and(|r| !r.task.is_finished()) {
            return Ok(());
        }
        let generation = self.inner.generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let cancel = CancellationToken::new();
        self.set_live(&id, |l| {
            *l = Live { state: Some(BackendState::Starting), ..Live::default() };
        });
        let manifest = m.manifest.clone();
        let this = self.clone();
        let spec: supervisor::SpecFn = Box::new(move || {
            let token = this.inner.tokens.issue(ModuleGrant::from_manifest(&manifest));
            this.resolve_launch(&manifest, &token)
        });
        let this = self.clone();
        let ev_id = id.clone();
        let on_event: supervisor::EventFn = Arc::new(move |ev| this.on_supervisor_event(&ev_id, ev));
        let this = self.clone();
        let task_id = id.clone();
        let policy = self.inner.cfg.restart;
        let child_cancel = cancel.clone();
        let task = tokio::spawn(async move {
            let outcome = supervisor::run(spec, policy, child_cancel, on_event).await;
            this.on_supervisor_exit(&task_id, generation, outcome).await;
        });
        running.insert(id, Running { cancel, task, generation });
        drop(running);
        self.emit_state(m);
        Ok(())
    }

    fn on_supervisor_event(&self, id: &str, ev: SupervisorEvent) {
        match ev {
            SupervisorEvent::Started { pid } => self.set_live(id, |l| {
                l.state = Some(BackendState::Running);
                l.pid = Some(pid);
            }),
            SupervisorEvent::Failed { error, .. } => {
                self.inner.tokens.revoke(id);
                self.set_live(id, |l| {
                    l.pid = None;
                    l.error = Some(error);
                });
            }
            SupervisorEvent::Restarting { .. } => self.set_live(id, |l| {
                l.state = Some(BackendState::Restarting);
                l.restarts += 1;
            }),
            SupervisorEvent::Log { stream, line } => {
                {
                    let mut logs = self.inner.logs.write();
                    let buf = logs.entry(id.to_owned()).or_default();
                    if buf.len() >= MAX_LOG_LINES {
                        buf.pop_front();
                    }
                    buf.push_back((stream, line.clone()));
                }
                self.inner.sink.emit(ModuleHostEvent::Log { id: id.to_owned(), stream, line });
                return;
            }
        }
        let live = self.inner.live.read().get(id).cloned().unwrap_or_default();
        self.inner.sink.emit(ModuleHostEvent::StateChanged {
            id: id.to_owned(),
            enabled: true,
            state: live.state.unwrap_or(BackendState::Stopped),
            error: live.error,
        });
    }

    async fn on_supervisor_exit(&self, id: &str, generation: u64, outcome: Outcome) {
        self.inner.tokens.revoke(id);
        {
            let mut running = self.inner.running.lock().await;
            if running.get(id).is_some_and(|r| r.generation == generation) {
                running.remove(id);
            }
        }
        match outcome {
            Outcome::Stopped => self.set_live(id, |l| {
                l.state = Some(BackendState::Stopped);
                l.pid = None;
            }),
            Outcome::Quarantined { reason } => {
                tracing::warn!(module = %id, %reason, "external module quarantined");
                // Persist first, so a reader that sees the state also sees the reason.
                let stored = match self.inner.store.get(id).await {
                    Ok(Some(mut m)) => {
                        m.quarantined = Some(reason.clone());
                        if let Err(e) = self.inner.store.save(&m).await {
                            tracing::error!(module = %id, error = %e, "could not persist the quarantine");
                        }
                        Some(m)
                    }
                    Ok(None) => None,
                    Err(e) => {
                        tracing::error!(module = %id, error = %e, "could not load the quarantined module");
                        None
                    }
                };
                self.set_live(id, |l| {
                    l.state = Some(BackendState::Quarantined);
                    l.pid = None;
                });
                if let Some(m) = stored {
                    self.inner.sink.emit(ModuleHostEvent::Quarantined { id: id.to_owned(), reason });
                    self.emit_state(&m);
                }
            }
        }
    }

    async fn stop_backend(&self, id: &str) {
        let r = self.inner.running.lock().await.remove(id);
        self.inner.tokens.revoke(id);
        if let Some(r) = r {
            r.cancel.cancel();
            let _ = r.task.await;
        }
        self.set_live(id, |l| {
            l.state = Some(BackendState::Stopped);
            l.pid = None;
            l.stop_reason = None;
        });
    }

    /// [`ModuleHostService::install`] where the backend of an enabled module
    /// (an update keeps the enabled flag) only starts when `may_start` allows
    /// it — the core refuses to start a module whose built-in requirements are
    /// disabled; it is then left stopped (the old backend is stopped either way).
    ///
    /// # Errors
    /// As [`ModuleHostService::install`].
    pub async fn install_gated(
        &self,
        bytes: Vec<u8>,
        accepted_sha256: &str,
        may_start: impl FnOnce(&ModuleManifest) -> bool + Send,
    ) -> ModuleResult<ExternalModuleStatus> {
        let _op = self.inner.ops.lock().await;
        let pkg = tokio::task::spawn_blocking(move || package::parse(&bytes))
            .await
            .map_err(|e| ModuleError::Internal(e.to_string()))??;
        if !pkg.sha256.eq_ignore_ascii_case(accepted_sha256.trim()) {
            return Err(ModuleError::Conflict(
                "the package differs from the one whose permissions were accepted; inspect it again".into(),
            ));
        }
        let (trust, existing) = self.check(&pkg).await?;
        let id = pkg.manifest.id.clone();
        self.stop_backend(&id).await;
        let dest = package_dir(&self.inner.cfg.modules_dir, &id);
        let pkg = Arc::new(pkg);
        let p2 = Arc::clone(&pkg);
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            package::extract_to(&p2, &dest)
        })
        .await
        .map_err(|e| ModuleError::Internal(e.to_string()))??;
        let now = Utc::now();
        let record = InstalledModule {
            manifest: pkg.manifest.clone(),
            enabled: existing.as_ref().is_some_and(|m| m.enabled),
            quarantined: None,
            signer_key_id: trust.signer().map(|s| s.key_id.clone()),
            signer_fingerprint: trust.signer().map(|s| s.fingerprint.clone()),
            trusted: matches!(trust, Trust::Trusted(_)),
            sha256: pkg.sha256.clone(),
            installed_at: existing.as_ref().map_or(now, |m| m.installed_at),
            updated_at: now,
        };
        self.inner.store.save(&record).await?;
        self.inner.logs.write().remove(&id);
        self.inner.sink.emit(ModuleHostEvent::Installed { id: id.clone(), version: record.manifest.version.clone() });
        if record.enabled && record.manifest.backend.is_some() && may_start(&record.manifest) {
            self.spawn_backend(&record).await?;
        }
        Ok(self.status_of(record))
    }
}

#[async_trait]
impl ModuleHostService for ModuleHost {
    async fn list(&self) -> ModuleResult<Vec<ExternalModuleStatus>> {
        Ok(self.inner.store.list().await?.into_iter().map(|m| self.status_of(m)).collect())
    }

    async fn inspect(&self, bytes: Vec<u8>) -> ModuleResult<ModulePreview> {
        let pkg = tokio::task::spawn_blocking(move || package::parse(&bytes))
            .await
            .map_err(|e| ModuleError::Internal(e.to_string()))??;
        let (trust, existing) = self.check(&pkg).await?;
        Ok(ModulePreview {
            sha256: pkg.sha256.clone(),
            trusted: matches!(trust, Trust::Trusted(_)),
            signer_key_id: trust.signer().map(|s| s.key_id.clone()),
            signer_fingerprint: trust.signer().map(|s| s.fingerprint.clone()),
            installed_version: existing.map(|m| m.manifest.version),
            manifest: pkg.manifest,
        })
    }

    async fn install(&self, bytes: Vec<u8>, accepted_sha256: &str) -> ModuleResult<ExternalModuleStatus> {
        self.install_gated(bytes, accepted_sha256, |_| true).await
    }

    async fn uninstall(&self, id: &str) -> ModuleResult<()> {
        let _op = self.inner.ops.lock().await;
        self.installed(id).await?;
        self.stop_backend(id).await;
        let dir = self.inner.cfg.modules_dir.join(id);
        if !crate::manifest::valid_module_id(id) || dir.parent() != Some(self.inner.cfg.modules_dir.as_path()) {
            return Err(ModuleError::Invalid(format!("invalid module id `{id}`")));
        }
        tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        })
        .await
        .map_err(|e| ModuleError::Internal(e.to_string()))??;
        self.inner.store.delete(id).await?;
        self.inner.live.write().remove(id);
        self.inner.logs.write().remove(id);
        self.inner.sink.emit(ModuleHostEvent::Uninstalled { id: id.to_owned() });
        Ok(())
    }

    async fn enable(&self, id: &str) -> ModuleResult<ExternalModuleStatus> {
        let _op = self.inner.ops.lock().await;
        let mut m = self.installed(id).await?;
        for req in m.manifest.requires.iter().filter(|r| r.contains('.')) {
            match self.inner.store.get(req).await? {
                Some(r) if r.enabled => {}
                _ => {
                    return Err(ModuleError::Conflict(format!("required module `{req}` is not installed and enabled")))
                }
            }
        }
        m.enabled = true;
        m.quarantined = None;
        self.inner.store.save(&m).await?;
        self.set_live(id, |l| *l = Live::default());
        if m.manifest.backend.is_some() {
            self.spawn_backend(&m).await?;
        } else {
            self.emit_state(&m);
        }
        Ok(self.status_of(m))
    }

    async fn disable(&self, id: &str) -> ModuleResult<ExternalModuleStatus> {
        let _op = self.inner.ops.lock().await;
        self.installed(id).await?;
        self.stop_backend(id).await;
        // Reload: the supervisor may have just recorded a quarantine. Disabling
        // is the user's decision and enabling starts fresh, so it is cleared.
        let mut m = self.installed(id).await?;
        m.enabled = false;
        m.quarantined = None;
        self.inner.store.save(&m).await?;
        self.emit_state(&m);
        Ok(self.status_of(m))
    }

    async fn start(&self, id: &str) -> ModuleResult<ExternalModuleStatus> {
        let _op = self.inner.ops.lock().await;
        let m = self.installed(id).await?;
        if !m.enabled {
            return Err(ModuleError::Conflict(format!("module `{id}` is disabled")));
        }
        if let Some(reason) = &m.quarantined {
            return Err(ModuleError::Denied(format!("module `{id}` is quarantined ({reason}); enable it again")));
        }
        if m.manifest.backend.is_none() {
            return Err(ModuleError::Invalid(format!("module `{id}` has no backend")));
        }
        self.spawn_backend(&m).await?;
        Ok(self.status_of(m))
    }

    async fn stop(&self, id: &str) -> ModuleResult<ExternalModuleStatus> {
        let _op = self.inner.ops.lock().await;
        let m = self.installed(id).await?;
        self.stop_backend(id).await;
        self.emit_state(&m);
        Ok(self.status_of(m))
    }
}
