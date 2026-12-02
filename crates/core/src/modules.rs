//! Switchable modules (Orkestr 2.0): selection, persistence, dependency
//! resolution, RPC gating and runtime state.
//!
//! * The catalogue is [`orkestr_protocol::methods::modules::CATALOG`].
//! * The selection lives in `<config_dir>/modules.json`
//!   (`{ "version": 1, "enabled": { "<id>": bool } }`); a missing id takes its
//!   catalogue default. A broken file is moved aside to `modules.json.bak`
//!   (never silently overwritten) and the defaults apply. Without a user file
//!   the installer seed ([`crate::CoreConfig::modules_seed`]) is copied.
//! * [`crate::CoreConfig::modules_override`], else `ORKESTR_MODULES`
//!   (`all` / `voice,codex`), replaces the selection for one run.
//! * [`ModuleRegistry::check_method`] is the gate of `RpcRouter::dispatch`:
//!   a method of a disabled module fails with `module_disabled`.
//! * Start / stop of the modules' background work: [`lifecycle`]; module
//!   crates linked into the build ([`crate::module_api::Module`]) start and
//!   stop through their trait, the rest through the lifecycle's own table.

pub mod lifecycle;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use orkestr_protocol::methods::modules::{
    self as m, ModuleInfo, ModuleKind, ModuleSpec, ModuleState, CATALOG, CONFIG_VERSION, CORE_AREAS, CORE_ID,
};
use orkestr_protocol::RpcError;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::config::ModulesOverride;

/// File name of the user's selection inside the config dir.
pub const FILE_NAME: &str = "modules.json";
/// Environment override (`all`, `none`, or `id,id,…`).
pub const ENV_VAR: &str = "ORKESTR_MODULES";
/// How long a call of a starting module waits for its start
/// ([`ModuleRegistry::wait_started`]).
pub const START_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// On-disk format of `modules.json` / `modules.default.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModulesFile {
    /// Format version ([`CONFIG_VERSION`]).
    #[serde(default = "config_version")]
    pub version: u32,
    /// Explicit choices; unknown ids (e.g. external modules) are kept as is.
    #[serde(default)]
    pub enabled: BTreeMap<String, bool>,
}

fn config_version() -> u32 {
    CONFIG_VERSION
}

/// Runtime bookkeeping of one built-in module.
#[derive(Debug, Default)]
struct Runtime {
    /// Its background work runs in this process.
    active: bool,
    /// It was started at least once in this process.
    started_once: bool,
    /// Its start is under way (boot runs in the background).
    starting: bool,
    /// Last start error.
    error: Option<String>,
    /// Cancels the module's background tasks.
    token: Option<CancellationToken>,
}

#[derive(Debug)]
struct Inner {
    /// Explicit choices as persisted (incl. unknown ids).
    file: ModulesFile,
    /// Effective desired state of every catalogue module.
    enabled: BTreeMap<&'static str, bool>,
    runtime: BTreeMap<&'static str, Runtime>,
}

/// The module registry of a running core (`Services::modules`).
#[derive(Debug)]
pub struct ModuleRegistry {
    path: PathBuf,
    version: String,
    inner: Mutex<Inner>,
    /// Per-module count of background tasks started (observable in tests and diagnostics).
    tasks: BTreeMap<&'static str, AtomicU64>,
    /// The boot sequence ran (before it, enabled modules report `stopped`).
    booted: AtomicBool,
    /// Serializes `modules.setEnabled`, the background boot and the start /
    /// stop they trigger (an `Arc` so the boot task can own the guard).
    pub(crate) op: Arc<tokio::sync::Mutex<()>>,
    /// Bumped on every runtime change (start finished, failed, stopped):
    /// callers of a starting module wait on it ([`Self::wait_started`]).
    changed: tokio::sync::watch::Sender<u64>,
    /// Serializes "module X is up" + the `on_module_started` notifications
    /// (modules start concurrently at boot).
    pub(crate) notify: tokio::sync::Mutex<()>,
    /// Resources the lifecycle needs (set once at boot).
    pub(crate) boot: Mutex<Option<lifecycle::Boot>>,
    /// Module crates linked into this build (set once at start).
    linked: OnceLock<Vec<Arc<dyn crate::module_api::Module>>>,
}

/// One change produced by [`ModuleRegistry::plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// Module.
    pub id: &'static str,
    /// New desired state.
    pub enabled: bool,
}

impl ModuleRegistry {
    /// Loads the selection for a core whose config dir is `config_dir`.
    ///
    /// Never fails: an unreadable / broken file is logged (and moved to
    /// `.bak`), the catalogue defaults apply.
    #[must_use]
    pub fn load(
        config_dir: &Path,
        seed: Option<&Path>,
        override_: Option<ModulesOverride>,
        version: impl Into<String>,
    ) -> Self {
        let path = config_dir.join(FILE_NAME);
        if !path.exists() {
            if let Some(seed) = seed {
                copy_seed(seed, &path);
            }
        }
        let file = read_file(&path);
        let enabled = resolve(&file, override_.as_ref());
        let runtime = CATALOG.iter().map(|s| (s.id, Runtime::default())).collect();
        Self {
            path,
            version: version.into(),
            inner: Mutex::new(Inner { file, enabled, runtime }),
            tasks: CATALOG.iter().map(|s| (s.id, AtomicU64::new(0))).collect(),
            booted: AtomicBool::new(false),
            op: Arc::new(tokio::sync::Mutex::new(())),
            changed: tokio::sync::watch::channel(0).0,
            notify: tokio::sync::Mutex::new(()),
            boot: Mutex::new(None),
            linked: OnceLock::new(),
        }
    }

    /// Records the module crates linked into this build (once, at start;
    /// later calls are ignored).
    pub fn link(&self, linked: Vec<Arc<dyn crate::module_api::Module>>) {
        let _ = self.linked.set(linked);
    }

    /// The module crates linked into this build (link order).
    #[must_use]
    pub fn linked(&self) -> Vec<Arc<dyn crate::module_api::Module>> {
        self.linked.get().cloned().unwrap_or_default()
    }

    /// The linked module crate `id`, if any.
    #[must_use]
    pub fn module(&self, id: &str) -> Option<Arc<dyn crate::module_api::Module>> {
        self.linked.get().and_then(|l| l.iter().find(|m| m.id() == id).cloned())
    }

    /// Cancellation token of a running module.
    #[must_use]
    pub(crate) fn token(&self, id: &str) -> Option<CancellationToken> {
        self.inner.lock().runtime.get(id).and_then(|r| r.token.clone())
    }

    /// Path of the user's `modules.json`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether module `id` is enabled (the core and unknown ids: `true`).
    #[must_use]
    pub fn is_enabled(&self, id: &str) -> bool {
        self.inner.lock().enabled.get(id).copied().unwrap_or(true)
    }

    /// Whether the background work of `id` runs in this process (the core: `true`).
    #[must_use]
    pub fn is_active(&self, id: &str) -> bool {
        self.inner.lock().runtime.get(id).is_none_or(|r| r.active)
    }

    /// Background tasks started for `id` so far in this process.
    #[must_use]
    pub fn tasks_started(&self, id: &str) -> u64 {
        self.tasks.get(id).map_or(0, |c| c.load(Ordering::Relaxed))
    }

    pub(crate) fn note_tasks(&self, id: &str, n: u64) {
        if let Some(c) = self.tasks.get(id) {
            c.fetch_add(n, Ordering::Relaxed);
        }
    }

    /// RPC gate: `module_disabled` when `method` belongs to a disabled module.
    ///
    /// # Errors
    /// `module_disabled` with data `{ "module": id }`.
    pub fn check_method(&self, method: &str) -> Result<(), RpcError> {
        match m::module_of_method(method) {
            Some(spec) if !self.is_enabled(spec.id) => Err(RpcError::module_disabled(spec.id, method)),
            _ => Ok(()),
        }
    }

    /// Waits until the module of `method` has finished starting (boot starts
    /// modules in the background, the core answers meanwhile). Returns at
    /// once for core methods and modules that are not starting.
    ///
    /// # Errors
    /// `conflict` with data `{ "module": id, "reason": "starting" }` when the
    /// module is still starting after [`START_WAIT`].
    pub async fn wait_started(&self, method: &str) -> Result<(), RpcError> {
        let Some(spec) = m::module_of_method(method) else { return Ok(()) };
        if !self.is_starting(spec.id) {
            return Ok(());
        }
        let mut rx = self.changed.subscribe();
        let wait = async {
            while self.is_starting(spec.id) {
                if rx.changed().await.is_err() {
                    break;
                }
            }
        };
        tokio::time::timeout(START_WAIT, wait).await.map_err(|_| {
            RpcError::conflict(format!("module `{}` is still starting; try again shortly", spec.id))
                .with_data(serde_json::json!({ "module": spec.id, "reason": "starting" }))
        })
    }

    /// Whether module `id` is being started.
    #[must_use]
    pub fn is_starting(&self, id: &str) -> bool {
        self.inner.lock().runtime.get(id).is_some_and(|r| r.starting)
    }

    /// Waits until no module is starting (the background boot finished, or
    /// `timeout` elapsed); `true` when nothing is starting any more.
    pub async fn wait_all_started(&self, timeout: std::time::Duration) -> bool {
        let mut rx = self.changed.subscribe();
        let any = || self.inner.lock().runtime.values().any(|r| r.starting) || !self.booted.load(Ordering::Acquire);
        tokio::time::timeout(timeout, async {
            while any() {
                if rx.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
        .is_ok()
    }

    pub(crate) fn set_starting(&self, id: &str, starting: bool) {
        if let Some(r) = self.inner.lock().runtime.get_mut(id) {
            r.starting = starting;
        }
        self.bump();
    }

    fn bump(&self) {
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// The changes needed to set `id` to `enabled` (requirements first when
    /// enabling, dependents first when disabling). Empty when nothing changes.
    ///
    /// # Errors
    /// `not_found` (unknown id), `bad_request` (disabling the core),
    /// `conflict` with `{ module, requiredBy }` (enabled dependents, no cascade).
    pub fn plan(&self, id: &str, enabled: bool, cascade: bool) -> Result<Vec<Change>, RpcError> {
        if id == CORE_ID {
            return if enabled { Ok(Vec::new()) } else { Err(RpcError::bad_request("the core cannot be disabled")) };
        }
        let Some(spec) = m::spec(id) else {
            return Err(RpcError::not_found(format!("unknown module `{id}`")));
        };
        let current = self.inner.lock().enabled.clone();
        let mut out = Vec::new();
        if enabled {
            let mut order = Vec::new();
            requirements_closure(spec.id, &mut order);
            for r in order {
                if !current.get(r).copied().unwrap_or(false) {
                    out.push(Change { id: r, enabled: true });
                }
            }
        } else {
            let dependents: Vec<&'static str> =
                dependents_closure(spec.id).into_iter().filter(|d| current.get(d).copied().unwrap_or(false)).collect();
            if !dependents.is_empty() && !cascade {
                return Err(RpcError::conflict(format!(
                    "module `{id}` is required by enabled modules: {}",
                    dependents.join(", ")
                ))
                .with_data(serde_json::json!({ "module": id, "requiredBy": dependents })));
            }
            for d in dependents {
                out.push(Change { id: d, enabled: false });
            }
            if current.get(spec.id).copied().unwrap_or(false) {
                out.push(Change { id: spec.id, enabled: false });
            }
        }
        Ok(out)
    }

    /// Applies `changes` to the desired state and persists them atomically.
    ///
    /// # Errors
    /// The file cannot be written (the in-memory state is left unchanged).
    pub fn commit(&self, changes: &[Change]) -> Result<(), RpcError> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut inner = self.inner.lock();
        let mut file = inner.file.clone();
        file.version = CONFIG_VERSION;
        for c in changes {
            file.enabled.insert(c.id.to_owned(), c.enabled);
        }
        write_atomic(&self.path, &file).map_err(|e| {
            tracing::error!(error = %e, path = %self.path.display(), "cannot save the module selection");
            RpcError::internal("cannot save the module selection")
        })?;
        inner.file = file;
        for c in changes {
            inner.enabled.insert(c.id, c.enabled);
        }
        Ok(())
    }

    /// [`Self::commit`] for `modules.setEnabled`: the modules it enables report
    /// `starting` from the moment they count as enabled until the lifecycle
    /// has started them (`lifecycle::apply` starts them one after the other,
    /// requirements first). Without this, a `modules.list` during the apply
    /// saw e.g. `cluster` as `restartRequired` while `remote` was still starting.
    ///
    /// # Errors
    /// See [`Self::commit`] (the starting marks are cleared again).
    pub fn commit_starting(&self, changes: &[Change]) -> Result<(), RpcError> {
        let enabling: Vec<&'static str> = changes.iter().filter(|c| c.enabled).map(|c| c.id).collect();
        for id in &enabling {
            self.set_starting(id, true);
        }
        self.commit(changes).inspect_err(|_| {
            for id in &enabling {
                self.set_starting(id, false);
            }
        })
    }

    pub(crate) fn mark_booted(&self) {
        self.booted.store(true, Ordering::Release);
        self.bump();
    }

    pub(crate) fn started_once(&self, id: &str) -> bool {
        self.inner.lock().runtime.get(id).is_some_and(|r| r.started_once)
    }

    pub(crate) fn set_started(&self, id: &str, token: CancellationToken) {
        if let Some(r) = self.inner.lock().runtime.get_mut(id) {
            r.active = true;
            r.started_once = true;
            r.error = None;
            r.token = Some(token);
        }
        self.bump();
    }

    pub(crate) fn set_failed(&self, id: &str, error: String) {
        if let Some(r) = self.inner.lock().runtime.get_mut(id) {
            r.active = false;
            r.error = Some(error);
            if let Some(t) = r.token.take() {
                t.cancel();
            }
        }
        self.bump();
    }

    pub(crate) fn set_stopped(&self, id: &str) {
        if let Some(r) = self.inner.lock().runtime.get_mut(id) {
            r.active = false;
            r.error = None;
            if let Some(t) = r.token.take() {
                t.cancel();
            }
        }
        self.bump();
    }

    pub(crate) fn clear_error(&self, id: &str) {
        if let Some(r) = self.inner.lock().runtime.get_mut(id) {
            r.error = None;
        }
    }

    /// State of module `id` (catalogue ids only).
    #[must_use]
    pub fn state(&self, id: &str) -> ModuleState {
        let inner = self.inner.lock();
        let enabled = inner.enabled.get(id).copied().unwrap_or(true);
        let Some(rt) = inner.runtime.get(id) else { return ModuleState::Running };
        let booted = self.booted.load(Ordering::Acquire);
        match (enabled, rt.active) {
            (true, true) => ModuleState::Running,
            (false, false) => ModuleState::Disabled,
            (true, false) if rt.starting => ModuleState::Starting,
            (true, false) if rt.error.is_some() => ModuleState::Failed,
            (true, false) if !booted => ModuleState::Stopped,
            _ => ModuleState::RestartRequired,
        }
    }

    /// Every module (core first, then the catalogue).
    #[must_use]
    pub fn list(&self) -> Vec<ModuleInfo> {
        let mut out = Vec::with_capacity(CATALOG.len() + 1);
        out.push(ModuleInfo {
            id: CORE_ID.to_owned(),
            kind: ModuleKind::Core,
            enabled: true,
            state: ModuleState::Running,
            requires: Vec::new(),
            required_by: Vec::new(),
            areas: CORE_AREAS.iter().map(|s| (*s).to_owned()).collect(),
            version: self.version.clone(),
            name: None,
            description: None,
            error: None,
        });
        for spec in CATALOG {
            out.push(self.info(spec));
        }
        out
    }

    fn info(&self, spec: &ModuleSpec) -> ModuleInfo {
        let state = self.state(spec.id);
        let (enabled, error) = {
            let inner = self.inner.lock();
            (
                inner.enabled.get(spec.id).copied().unwrap_or(spec.default_enabled),
                inner.runtime.get(spec.id).and_then(|r| r.error.clone()),
            )
        };
        ModuleInfo {
            id: spec.id.to_owned(),
            kind: ModuleKind::Builtin,
            enabled,
            state,
            requires: spec.requires.iter().map(|s| (*s).to_owned()).collect(),
            required_by: m::required_by(spec.id).into_iter().map(str::to_owned).collect(),
            areas: spec.areas.iter().map(|s| (*s).to_owned()).collect(),
            version: self.version.clone(),
            name: None,
            description: None,
            error: if state == ModuleState::Failed { error } else { None },
        }
    }

    /// Ids of the catalogue modules currently enabled, in catalogue order.
    #[must_use]
    pub fn enabled_ids(&self) -> Vec<&'static str> {
        let inner = self.inner.lock();
        CATALOG.iter().map(|s| s.id).filter(|id| inner.enabled.get(id).copied().unwrap_or(false)).collect()
    }
}

/// Requirements of `id` (transitive, deepest first) followed by `id`.
fn requirements_closure(id: &'static str, out: &mut Vec<&'static str>) {
    if out.contains(&id) {
        return;
    }
    if let Some(spec) = m::spec(id) {
        for r in spec.requires {
            requirements_closure(r, out);
        }
    }
    out.push(id);
}

/// Modules that (transitively) require `id`, outermost dependents first.
fn dependents_closure(id: &str) -> Vec<&'static str> {
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    fn visit(id: &str, seen: &mut BTreeSet<&'static str>, order: &mut Vec<&'static str>) {
        for d in m::required_by(id) {
            if seen.insert(d) {
                visit(d, seen, order);
                order.push(d);
            }
        }
    }
    visit(id, &mut seen, &mut order);
    order
}

/// Effective selection: explicit choices over defaults, the override over
/// both, then requirements pulled in.
fn resolve(file: &ModulesFile, override_: Option<&ModulesOverride>) -> BTreeMap<&'static str, bool> {
    let mut enabled: BTreeMap<&'static str, bool> = match override_ {
        Some(ModulesOverride::All) => CATALOG.iter().map(|s| (s.id, true)).collect(),
        Some(ModulesOverride::Only(ids)) => {
            for id in ids {
                if m::spec(id).is_none() {
                    tracing::warn!(module = %id, "{ENV_VAR}: unknown module ignored");
                }
            }
            CATALOG.iter().map(|s| (s.id, ids.iter().any(|i| i == s.id))).collect()
        }
        None => CATALOG.iter().map(|s| (s.id, file.enabled.get(s.id).copied().unwrap_or(s.default_enabled))).collect(),
    };
    // an enabled module pulls in what it requires
    let wanted: Vec<&'static str> = enabled.iter().filter(|(_, on)| **on).map(|(id, _)| *id).collect();
    for id in wanted {
        let mut order = Vec::new();
        requirements_closure(id, &mut order);
        for r in order {
            if enabled.insert(r, true) == Some(false) {
                tracing::info!(module = r, required_by = id, "module enabled as a requirement");
            }
        }
    }
    enabled
}

fn parse(text: &str) -> Result<ModulesFile, String> {
    let f: ModulesFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if f.version != CONFIG_VERSION {
        return Err(format!("unsupported version {}", f.version));
    }
    Ok(f)
}

fn read_file(path: &Path) -> ModulesFile {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ModulesFile::default(),
        Err(e) => {
            tracing::error!(error = %e, path = %path.display(), "cannot read the module selection; using defaults");
            return ModulesFile::default();
        }
    };
    match parse(&text) {
        Ok(f) => f,
        Err(e) => {
            let bak = path.with_extension("json.bak");
            tracing::error!(error = %e, path = %path.display(), backup = %bak.display(), "module selection is broken; moved aside, using defaults");
            if let Err(e) = std::fs::rename(path, &bak) {
                tracing::error!(error = %e, "cannot move the broken module selection aside");
            }
            ModulesFile::default()
        }
    }
}

fn copy_seed(seed: &Path, path: &Path) {
    let text = match std::fs::read_to_string(seed) {
        Ok(t) => t,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(error = %e, seed = %seed.display(), "cannot read the installer module seed");
            }
            return;
        }
    };
    match parse(&text) {
        Ok(f) => {
            if let Err(e) = write_atomic(path, &f) {
                tracing::error!(error = %e, "cannot write the module selection from the installer seed");
            } else {
                tracing::info!(seed = %seed.display(), "module selection seeded by the installer");
            }
        }
        Err(e) => tracing::warn!(error = %e, seed = %seed.display(), "installer module seed is broken; ignored"),
    }
}

fn write_atomic(path: &Path, file: &ModulesFile) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(file).map_err(std::io::Error::other)?;
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(dir: &Path, over: Option<ModulesOverride>) -> ModuleRegistry {
        ModuleRegistry::load(dir, None, over, "test")
    }

    #[test]
    fn defaults_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let r = reg(dir.path(), None);
        for spec in CATALOG {
            assert_eq!(r.is_enabled(spec.id), spec.default_enabled, "{}", spec.id);
        }
        assert!(!r.is_enabled("computer"));
        assert!(r.is_enabled(CORE_ID));
        assert!(!r.path().exists(), "defaults are not written");
    }

    #[test]
    fn reads_the_file_and_keeps_unknown_ids() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE_NAME),
            r#"{"version":1,"enabled":{"voice":false,"computer":true,"acme.ext":true}}"#,
        )
        .unwrap();
        let r = reg(dir.path(), None);
        assert!(!r.is_enabled("voice"));
        assert!(r.is_enabled("computer"));
        assert!(r.is_enabled("codex"), "missing id → default");
        r.commit(&[Change { id: "codex", enabled: false }]).unwrap();
        let back: ModulesFile = serde_json::from_str(&std::fs::read_to_string(r.path()).unwrap()).unwrap();
        assert_eq!(back.enabled.get("acme.ext"), Some(&true));
        assert_eq!(back.enabled.get("codex"), Some(&false));
        assert_eq!(back.enabled.get("voice"), Some(&false));
    }

    #[test]
    fn seed_is_copied_only_without_a_user_file() {
        let dir = tempfile::tempdir().unwrap();
        let seed = dir.path().join("modules.default.json");
        std::fs::write(&seed, r#"{"version":1,"enabled":{"voice":false}}"#).unwrap();
        let cfg = dir.path().join("config");
        let r = ModuleRegistry::load(&cfg, Some(&seed), None, "t");
        assert!(!r.is_enabled("voice"));
        assert!(cfg.join(FILE_NAME).exists(), "seed copied");
        // the user's file wins over a later seed
        std::fs::write(&seed, r#"{"version":1,"enabled":{"voice":true,"codex":false}}"#).unwrap();
        let r = ModuleRegistry::load(&cfg, Some(&seed), None, "t");
        assert!(!r.is_enabled("voice"));
        assert!(r.is_enabled("codex"));
        // a missing / broken seed is ignored
        let r = ModuleRegistry::load(&dir.path().join("c2"), Some(&dir.path().join("nope.json")), None, "t");
        assert!(r.is_enabled("voice"));
        std::fs::write(&seed, "{oops").unwrap();
        let r = ModuleRegistry::load(&dir.path().join("c3"), Some(&seed), None, "t");
        assert!(r.is_enabled("voice"));
        assert!(!dir.path().join("c3").join(FILE_NAME).exists());
    }

    #[test]
    fn broken_file_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "{not json").unwrap();
        let r = reg(dir.path(), None);
        assert!(r.is_enabled("voice"), "defaults");
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(dir.path().join("modules.json.bak")).unwrap(), "{not json");
        // wrong version is broken too
        std::fs::write(&path, r#"{"version":9,"enabled":{}}"#).unwrap();
        let _ = reg(dir.path(), None);
        assert!(!path.exists());
    }

    #[test]
    fn override_wins_and_pulls_requirements() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), r#"{"version":1,"enabled":{"voice":false}}"#).unwrap();
        let r = reg(dir.path(), Some(ModulesOverride::Only(vec!["voice".into(), "sync".into(), "bogus".into()])));
        assert!(r.is_enabled("voice"));
        assert!(r.is_enabled("sync"));
        assert!(r.is_enabled("remote"), "required by sync");
        assert!(!r.is_enabled("codex"));
        let r = reg(dir.path(), Some(ModulesOverride::All));
        assert!(CATALOG.iter().all(|s| r.is_enabled(s.id)));
        let r = reg(dir.path(), Some(ModulesOverride::Only(vec![])));
        assert!(r.enabled_ids().is_empty());
    }

    #[test]
    fn dependencies_and_cascade() {
        let dir = tempfile::tempdir().unwrap();
        let r = reg(dir.path(), Some(ModulesOverride::Only(vec!["plugins".into()])));
        // enabling pulls requirements first
        assert_eq!(
            r.plan("cluster", true, false).unwrap(),
            vec![Change { id: "remote", enabled: true }, Change { id: "cluster", enabled: true }]
        );
        assert_eq!(r.plan("marketplace", true, false).unwrap(), vec![Change { id: "marketplace", enabled: true }]);
        r.commit(&r.plan("marketplace", true, false).unwrap()).unwrap();
        // disabling a required module without cascade → conflict with the list
        let e = r.plan("plugins", false, false).unwrap_err();
        assert_eq!(e.code, orkestr_protocol::RpcErrorCode::Conflict);
        assert_eq!(e.data, Some(serde_json::json!({"module": "plugins", "requiredBy": ["marketplace"]})));
        assert_eq!(
            r.plan("plugins", false, true).unwrap(),
            vec![Change { id: "marketplace", enabled: false }, Change { id: "plugins", enabled: false }]
        );
        // nothing to do
        assert!(r.plan("plugins", true, false).unwrap().is_empty());
        assert!(r.plan("voice", false, false).unwrap().is_empty());
        assert!(r.plan(CORE_ID, true, false).unwrap().is_empty());
        assert_eq!(r.plan(CORE_ID, false, true).unwrap_err().code, orkestr_protocol::RpcErrorCode::BadRequest);
        assert_eq!(r.plan("nope", true, false).unwrap_err().code, orkestr_protocol::RpcErrorCode::NotFound);
    }

    #[test]
    fn gate_and_states() {
        let dir = tempfile::tempdir().unwrap();
        let r = reg(dir.path(), Some(ModulesOverride::Only(vec!["voice".into()])));
        assert!(r.check_method("voice.status").is_ok());
        assert!(r.check_method("modules.list").is_ok());
        assert!(r.check_method("projects.list").is_ok());
        let e = r.check_method("computer.cursorStart").unwrap_err();
        assert_eq!(e.code, orkestr_protocol::RpcErrorCode::ModuleDisabled);
        assert_eq!(e.data, Some(serde_json::json!({"module": "computer"})));
        assert!(r.check_method("nodes.enroll").is_err());
        assert!(r.check_method("nodes.list").is_ok());
        assert_eq!(r.state("voice"), ModuleState::Stopped, "enabled, not booted");
        assert_eq!(r.state("codex"), ModuleState::Disabled);
        r.mark_booted();
        assert_eq!(r.state("voice"), ModuleState::RestartRequired, "enabled but not running after boot");
        r.set_started("voice", CancellationToken::new());
        assert_eq!(r.state("voice"), ModuleState::Running);
        r.set_failed("codex", "boom".into());
        r.commit(&[Change { id: "codex", enabled: true }]).unwrap();
        assert_eq!(r.state("codex"), ModuleState::Failed);
        let list = r.list();
        assert_eq!(list[0].id, CORE_ID);
        assert_eq!(list.len(), CATALOG.len() + 1);
        let codex = list.iter().find(|m| m.id == "codex").unwrap();
        assert_eq!(codex.error.as_deref(), Some("boom"));
        let remote = list.iter().find(|m| m.id == "remote").unwrap();
        assert_eq!(remote.required_by, vec!["sync".to_owned(), "cluster".to_owned()]);
    }

    #[test]
    fn modules_being_enabled_report_starting_until_the_lifecycle_reaches_them() {
        let dir = tempfile::tempdir().unwrap();
        let r = reg(dir.path(), None);
        r.mark_booted();
        // cluster (default off) needs remote (default off): remote first, then cluster
        let changes = r.plan("cluster", true, false).unwrap();
        assert_eq!(changes, vec![Change { id: "remote", enabled: true }, Change { id: "cluster", enabled: true }]);
        r.commit_starting(&changes).unwrap();
        assert_eq!(r.state("remote"), ModuleState::Starting);
        assert_eq!(r.state("cluster"), ModuleState::Starting, "not restartRequired while remote starts");
        // the lifecycle starts remote, then cluster
        r.set_started("remote", CancellationToken::new());
        r.set_starting("remote", false);
        assert_eq!(r.state("remote"), ModuleState::Running);
        assert_eq!(r.state("cluster"), ModuleState::Starting);
        r.set_started("cluster", CancellationToken::new());
        r.set_starting("cluster", false);
        assert_eq!(r.state("cluster"), ModuleState::Running);
        // disabling marks nothing as starting
        r.commit_starting(&r.plan("remote", false, true).unwrap()).unwrap();
        r.set_stopped("cluster");
        r.set_stopped("remote");
        assert_eq!(r.state("cluster"), ModuleState::Disabled);
        assert_eq!(r.state("remote"), ModuleState::Disabled);
        assert!(!r.inner.lock().runtime.values().any(|rt| rt.starting));
    }
}
