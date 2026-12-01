//! External modules in the core (Orkestr 2.0, stage 4).
//!
//! [`ExternalModules`] wraps the [`ModuleHost`] of `orkestr-module-host`
//! (install store, supervised backend processes, scoped `okm_…` tokens) and
//! adds what needs the core:
//!
//! * the module host's events reach the event bus as `ModulesChanged`
//!   ([`ExternalModules::boot`] runs the pump);
//! * module connections: a WebSocket authenticated with a module token is a
//!   [`Principal::Module`]; every call passes [`authorize_call`]
//!   (`TokenRegistry::authorize`: the module's permissions, never local-only /
//!   admin / step-up methods, never `events.replay`) and is audited
//!   ([`audit_call`]); events are filtered by [`event_visible`];
//! * the UI ↔ backend channel: `modules.invoke` publishes an ephemeral
//!   `ModuleInvoke` event that only the module's own connections receive and
//!   waits for `modules.respond` ([`ExternalModules::invoke`]);
//! * `modules.list` rows for external modules ([`all_modules`]), `requires` of
//!   external modules on built-in ones (resolved through the catalogue): a
//!   module whose built-in requirement is disabled is not started (at boot it
//!   is listed as `failed` with the reason) and starts by itself once the
//!   requirement is enabled ([`start_waiting`]);
//! * module logs reach the app live as batched, ephemeral `ModuleLog` events
//!   (local app connections only, [`event_visible`]); `modules.statusItem`
//!   updates a status bar item through the ephemeral `ModuleStatusItem`;
//! * the emergency stop stops every backend and marks it
//!   ([`StopReason::EmergencyStop`]); nothing restarts by itself.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use orkestr_domain::{Actor, AuditOutcome};
use orkestr_module_host::supervisor::LogStream;
use orkestr_module_host::{
    BackendState, Denial, ExternalModuleStatus, ModuleError, ModuleEventSink, ModuleGrant, ModuleHost,
    ModuleHostConfig, ModuleHostEvent, ModuleHostService, ModuleManifest, StopReason, TokenRegistry,
};
use orkestr_protocol::event::EventKind;
use orkestr_protocol::methods::modules::{
    self as m, ModuleInfo, ModuleInvokePayload, ModuleKind, ModuleLogLine, ModuleLogPayload, ModuleState,
    ModulesChangedPayload,
};
use orkestr_protocol::{Event, NewEvent, RpcError, RpcErrorCode};
use orkestr_security::NewAudit;
use parking_lot::Mutex;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::rpc::{ModulePrincipal, Principal, RpcContext, RpcRouter};
use crate::services::Services;

/// Longest wait for `modules.respond` (and the default).
pub const MAX_INVOKE_TIMEOUT: Duration = Duration::from_secs(60);
/// Unanswered `modules.invoke` requests allowed per module.
pub const MAX_PENDING_PER_MODULE: usize = 64;
/// Max length of one `modules.log` line.
pub const MAX_LOG_CHARS: usize = 4000;
/// Max serialized size of a `modules.emit` payload.
pub const MAX_EMIT_BYTES: usize = 64 * 1024;
/// How often batched `ModuleLog` events go out (at most one per module per period).
pub const LOG_FLUSH_INTERVAL: Duration = Duration::from_millis(250);
/// Lines of one module per `ModuleLog` event; the rest of a burst is counted as dropped.
pub const MAX_LOG_BATCH: usize = 200;
/// The `error` of an enabled module stopped by the emergency stop (the app shows a translation).
pub const EMERGENCY_STOP_ERROR: &str = "stopped by the emergency stop";

struct Pending {
    module_id: String,
    tx: oneshot::Sender<Result<Value, RpcError>>,
}

/// Forwards module host events into the core (never blocks).
struct ChannelSink(mpsc::UnboundedSender<ModuleHostEvent>);

impl ModuleEventSink for ChannelSink {
    fn emit(&self, event: ModuleHostEvent) {
        let _ = self.0.send(event);
    }
}

/// External modules of this core (see the module docs).
pub struct ExternalModules {
    host: ModuleHost,
    pending: Mutex<HashMap<String, Pending>>,
    connections: Mutex<HashMap<String, Vec<Arc<str>>>>,
    router: OnceLock<Arc<RpcRouter>>,
    events: Mutex<Option<mpsc::UnboundedReceiver<ModuleHostEvent>>>,
}

impl std::fmt::Debug for ExternalModules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalModules").field("host", &self.host).finish_non_exhaustive()
    }
}

/// Error of the module host as an RPC error.
#[must_use]
pub fn module_err(e: ModuleError) -> RpcError {
    match e {
        ModuleError::NotFound(m) => RpcError::not_found(format!("module not found: {m}")),
        ModuleError::Invalid(m) | ModuleError::Package(m) => RpcError::bad_request(m),
        ModuleError::Abi(v) => RpcError::bad_request(format!("unsupported module ABI {v}")),
        ModuleError::Denied(m) | ModuleError::Signature(m) => RpcError::forbidden(m),
        ModuleError::Conflict(m) => RpcError::conflict(m),
        ModuleError::Backend(m) => {
            RpcError::conflict(format!("module backend: {m}")).with_data(serde_json::json!({ "reason": "backend" }))
        }
        other => {
            tracing::error!(error = %other, "module host failure");
            RpcError::internal(other.to_string())
        }
    }
}

impl ExternalModules {
    /// The host over the migrated database (module host + trust migrations),
    /// sharing the publisher trust store (`orkestr-trust`) with plugins; installed modules live in
    /// `<data_dir>/modules`.
    #[must_use]
    pub fn new(db: orkestr_storage::Db, trust: orkestr_trust::TrustStore, modules_dir: PathBuf, version: &str) -> Self {
        let app_version = semver::Version::parse(version).unwrap_or_else(|_| semver::Version::new(0, 0, 0));
        let (tx, rx) = mpsc::unbounded_channel();
        let host =
            ModuleHost::new(ModuleHostConfig::new(modules_dir, app_version), db, trust, Arc::new(ChannelSink(tx)));
        Self {
            host,
            pending: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
            router: OnceLock::new(),
            events: Mutex::new(Some(rx)),
        }
    }

    /// The module host.
    #[must_use]
    pub fn host(&self) -> &ModuleHost {
        &self.host
    }

    /// Live module tokens.
    #[must_use]
    pub fn tokens(&self) -> &TokenRegistry {
        self.host.tokens()
    }

    /// Wires the host once the RPC server is bound: the URL handed to
    /// backends, the router for `modules.call`, the event pump, then starts
    /// the backends of enabled modules.
    pub async fn boot(services: &Arc<Services>, router: Arc<RpcRouter>, url: &str, shutdown: CancellationToken) {
        let this = &services.external_modules;
        let _ = this.router.set(router);
        this.host.set_core_url(url);
        if let Some(rx) = this.events.lock().take() {
            tokio::spawn(pump(Arc::downgrade(services), rx, shutdown));
        }
        start_enabled(services, None).await;
    }

    /// The principal of a WebSocket authenticated with module token `token`.
    #[must_use]
    pub fn principal_for_token(&self, token: &str) -> Option<Principal> {
        let grant = self.host.tokens().grant(token)?;
        Some(Principal::Module(ModulePrincipal {
            module_id: grant.module_id.clone(),
            grant,
            token: Some(Arc::from(token)),
        }))
    }

    /// A backend connection of a module opened (`modules.invoke` needs one).
    pub fn connection_opened(&self, mp: &ModulePrincipal) {
        if let Some(token) = &mp.token {
            self.connections.lock().entry(mp.module_id.clone()).or_default().push(Arc::clone(token));
        }
    }

    /// A backend connection of a module closed.
    pub fn connection_closed(&self, mp: &ModulePrincipal) {
        let Some(token) = &mp.token else { return };
        let mut c = self.connections.lock();
        if let Some(list) = c.get_mut(&mp.module_id) {
            if let Some(i) = list.iter().position(|t| t == token) {
                list.swap_remove(i);
            }
            if list.is_empty() {
                c.remove(&mp.module_id);
            }
        }
    }

    /// Whether a backend connection of `module_id` with a live token is open
    /// (a stopped backend's connections keep nothing alive).
    #[must_use]
    pub fn is_connected(&self, module_id: &str) -> bool {
        let tokens = self.host.tokens();
        self.connections.lock().get(module_id).is_some_and(|list| list.iter().any(|t| tokens.grant(t).is_some()))
    }

    /// The router (set by [`Self::boot`]).
    ///
    /// # Errors
    /// Before boot.
    pub fn router(&self) -> Result<Arc<RpcRouter>, RpcError> {
        self.router.get().cloned().ok_or_else(|| RpcError::internal("the module host is not started"))
    }

    /// `modules.invoke`: asks the backend of `module_id` and waits for its
    /// `modules.respond`.
    ///
    /// # Errors
    /// Not installed / disabled (`module_disabled`) / not connected / timeout
    /// / the backend's error.
    pub async fn invoke(
        &self,
        services: &Services,
        p: m::InvokeModuleParams,
        correlation: orkestr_domain::CorrelationId,
    ) -> Result<Value, RpcError> {
        let status = self.host.get(&p.module_id).await.map_err(module_err)?;
        if !status.module.enabled {
            return Err(RpcError::module_disabled(&p.module_id, "modules.invoke"));
        }
        if status.module.manifest.backend.is_none() {
            return Err(RpcError::bad_request(format!("module `{}` has no backend", p.module_id)));
        }
        if p.method.is_empty() || p.method.len() > 128 {
            return Err(RpcError::bad_request("method must be 1..=128 chars"));
        }
        if !self.is_connected(&p.module_id) {
            return Err(RpcError::conflict(format!("the backend of module `{}` is not connected", p.module_id))
                .with_data(serde_json::json!({ "module": p.module_id, "reason": "not_connected" })));
        }
        let request_id = uuid::Uuid::now_v7().to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock();
            if pending.values().filter(|x| x.module_id == p.module_id).count() >= MAX_PENDING_PER_MODULE {
                return Err(RpcError::new(RpcErrorCode::RateLimited, "too many unanswered requests to this module"));
            }
            pending.insert(request_id.clone(), Pending { module_id: p.module_id.clone(), tx });
        }
        let ev = NewEvent::new(EventKind::ModuleInvoke(ModuleInvokePayload {
            module_id: p.module_id.clone(),
            request_id: request_id.clone(),
            method: p.method.clone(),
            params: p.params,
        }))
        .correlation(correlation);
        if let Err(e) = services.events.publish(ev).await {
            self.pending.lock().remove(&request_id);
            return Err(RpcError::internal(format!("could not deliver the request: {e}")));
        }
        let timeout = p.timeout_ms.map_or(MAX_INVOKE_TIMEOUT, |ms| Duration::from_millis(u64::from(ms)));
        let timeout = timeout.min(MAX_INVOKE_TIMEOUT);
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(RpcError::internal("the module request was dropped")),
            Err(_) => {
                self.pending.lock().remove(&request_id);
                Err(RpcError::internal(format!(
                    "module `{}` did not answer `{}` within {} ms",
                    p.module_id,
                    p.method,
                    timeout.as_millis()
                ))
                .with_data(serde_json::json!({ "module": p.module_id, "reason": "timeout" })))
            }
        }
    }

    /// `modules.respond` of `module_id`.
    ///
    /// # Errors
    /// Unknown request (or another module's).
    pub fn respond(&self, module_id: &str, p: m::RespondModuleParams) -> Result<(), RpcError> {
        let pending = {
            let mut map = self.pending.lock();
            match map.get(&p.request_id) {
                Some(x) if x.module_id == module_id => map.remove(&p.request_id),
                _ => None,
            }
        };
        let Some(pending) = pending else {
            return Err(RpcError::not_found(format!("no pending request `{}`", p.request_id)));
        };
        let answer = match p.error {
            Some(err) => Err(backend_error(module_id, &err)),
            None => Ok(p.result.unwrap_or(Value::Null)),
        };
        let _ = pending.tx.send(answer);
        Ok(())
    }

    /// Installs / updates a package (`modules.install`, marketplace). An
    /// update of an enabled module restarts its backend only when its built-in
    /// requirements are enabled, like at startup; otherwise it is left stopped
    /// (`modules.list`: `failed`, waiting for the disabled module) and starts
    /// once the requirement is enabled ([`start_waiting`]).
    ///
    /// # Errors
    /// The module host's.
    pub async fn install(
        &self,
        services: &Services,
        bytes: Vec<u8>,
        accepted_sha256: &str,
    ) -> Result<ExternalModuleStatus, ModuleError> {
        self.host
            .install_gated(bytes, accepted_sha256, |manifest| {
                let blocked = blocked_by_manifest(services, manifest);
                if !blocked.is_empty() {
                    tracing::info!(
                        module = %manifest.id,
                        waiting_for = ?blocked,
                        "updated external module waits for disabled modules"
                    );
                }
                blocked.is_empty()
            })
            .await
    }

    /// Stops every backend; returns how many were running (core shutdown).
    pub async fn stop_all(&self) -> usize {
        let n = self.host.stop_all(None).await.len();
        self.pending.lock().clear();
        n
    }

    /// Emergency stop: stops every backend and marks the ones that were
    /// running ([`StopReason::EmergencyStop`]); they stay enabled and are not
    /// restarted by anything but the user. Returns how many were running.
    pub async fn emergency_stop(&self) -> usize {
        let n = self.host.stop_all(Some(StopReason::EmergencyStop)).await.len();
        self.pending.lock().clear();
        n
    }
}

/// Starts the backends of enabled, non-quarantined modules whose built-in
/// requirements are enabled — all of them (`only = None`, core startup) or
/// those of `only`. A module waiting for a disabled built-in module is left
/// stopped (`modules.list` shows it as `failed` with the reason). Returns
/// the ids started.
pub async fn start_enabled(services: &Services, only: Option<&[String]>) -> Vec<String> {
    let mut started = Vec::new();
    for s in installed(services).await {
        let id = &s.module.manifest.id;
        if !s.module.enabled
            || s.module.quarantined.is_some()
            || s.module.manifest.backend.is_none()
            || only.is_some_and(|ids| !ids.contains(id))
        {
            continue;
        }
        let blocked = blocked_by(services, &s);
        if !blocked.is_empty() {
            tracing::info!(module = %id, waiting_for = ?blocked, "external module waits for disabled modules");
            continue;
        }
        match services.external_modules.host.start(id).await {
            Ok(_) => started.push(id.clone()),
            Err(e) => tracing::warn!(module = %id, error = %e, "module backend did not start"),
        }
    }
    started
}

/// After built-in modules `enabled` were switched on: starts the enabled
/// external modules that were waiting for them (stopped, not stopped by the
/// emergency stop, now with every requirement met). Not while "Stop All AI"
/// is engaged. Returns the ids started.
pub async fn start_waiting(services: &Services, enabled: &[&str]) -> Vec<String> {
    if enabled.is_empty() || services.security.emergency.flags().all_stopped {
        return Vec::new();
    }
    let waiting: Vec<String> = installed(services)
        .await
        .into_iter()
        .filter(|s| {
            s.state == BackendState::Stopped
                && s.stop_reason.is_none()
                && s.module.manifest.requires.iter().any(|r| enabled.contains(&r.as_str()))
        })
        .map(|s| s.module.manifest.id)
        .collect();
    if waiting.is_empty() {
        return Vec::new();
    }
    start_enabled(services, Some(&waiting)).await
}

/// Requirements of `status` that keep it from running: disabled built-in
/// modules and ids this Orkestr does not know (external requirements are
/// checked by the module host).
#[must_use]
pub fn blocked_by(services: &Services, status: &ExternalModuleStatus) -> Vec<String> {
    blocked_by_manifest(services, &status.module.manifest)
}

/// [`blocked_by`] of a manifest.
#[must_use]
pub fn blocked_by_manifest(services: &Services, manifest: &ModuleManifest) -> Vec<String> {
    manifest
        .requires
        .iter()
        .filter(|r| !r.contains('.') && r.as_str() != m::CORE_ID)
        .filter(|r| m::spec(r).is_none() || !services.modules.is_enabled(r))
        .cloned()
        .collect()
}

/// The error a module backend answered, as an RPC error (only codes a module
/// may use; anything else is `internal`).
fn backend_error(module_id: &str, err: &m::ModuleErrorBody) -> RpcError {
    let code = match err.code.as_str() {
        "bad_request" => RpcErrorCode::BadRequest,
        "not_found" => RpcErrorCode::NotFound,
        "conflict" => RpcErrorCode::Conflict,
        "forbidden" => RpcErrorCode::Forbidden,
        _ => RpcErrorCode::Internal,
    };
    let message: String = err.message.chars().take(2000).collect();
    let module_code: String = err.code.chars().take(64).collect();
    RpcError::new(code, message).with_data(serde_json::json!({ "module": module_id, "moduleCode": module_code }))
}

/// New log lines per module, waiting for the next `ModuleLog` flush.
#[derive(Default)]
struct LogBatch {
    lines: HashMap<String, (Vec<ModuleLogLine>, u32)>,
}

impl LogBatch {
    fn push(&mut self, id: String, stream: LogStream, line: String) {
        let (lines, dropped) = self.lines.entry(id).or_default();
        if lines.len() >= MAX_LOG_BATCH {
            *dropped = dropped.saturating_add(1);
            return;
        }
        let stream = match stream {
            LogStream::Stdout => "stdout",
            LogStream::Stderr => "stderr",
        };
        lines.push(ModuleLogLine { stream: stream.to_owned(), line });
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    async fn flush(&mut self, services: &Services) {
        for (module_id, (lines, dropped)) in self.lines.drain() {
            let ev = NewEvent::new(EventKind::ModuleLog(ModuleLogPayload { module_id, lines, dropped }));
            if let Err(e) = services.events.publish(ev).await {
                tracing::debug!(error = %e, "failed to publish ModuleLog");
            }
        }
    }
}

/// Forwards module host events: state changes as one coalesced
/// `ModulesChanged` per burst, log lines as `ModuleLog` batches every
/// [`LOG_FLUSH_INTERVAL`].
async fn pump(services: Weak<Services>, mut rx: mpsc::UnboundedReceiver<ModuleHostEvent>, shutdown: CancellationToken) {
    let mut logs = LogBatch::default();
    let mut tick = tokio::time::interval(LOG_FLUSH_INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let first = tokio::select! {
            () = shutdown.cancelled() => break,
            _ = tick.tick(), if !logs.is_empty() => {
                let Some(services) = services.upgrade() else { break };
                logs.flush(&services).await;
                continue;
            }
            ev = rx.recv() => match ev { Some(ev) => ev, None => break },
        };
        // Coalesce a burst (install + state change, restart steps) into one event.
        let mut changed = false;
        let mut next = Some(first);
        while let Some(ev) = next {
            match ev {
                ModuleHostEvent::Log { id, stream, line } => logs.push(id, stream, line),
                _ => changed = true,
            }
            next = rx.try_recv().ok();
        }
        if changed {
            let Some(services) = services.upgrade() else { break };
            publish_changed(&services, None).await;
        }
    }
}

/// Publishes `ModulesChanged` with every module.
pub async fn publish_changed(services: &Services, correlation: Option<orkestr_domain::CorrelationId>) {
    let modules = all_modules(services).await;
    let mut ev = NewEvent::new(EventKind::ModulesChanged(ModulesChangedPayload { modules }));
    if let Some(c) = correlation {
        ev = ev.correlation(c);
    }
    if let Err(e) = services.events.publish(ev).await {
        tracing::warn!(error = %e, "failed to publish ModulesChanged");
    }
}

/// `ModuleInfo` of an installed external module.
#[must_use]
pub fn info_of(s: &ExternalModuleStatus, required_by: Vec<String>) -> ModuleInfo {
    let enabled = s.module.enabled;
    let (state, error) = match (enabled, s.state) {
        (false, _) => (ModuleState::Disabled, None),
        (true, BackendState::None | BackendState::Running) => (ModuleState::Running, None),
        (true, BackendState::Stopped) if s.stop_reason == Some(StopReason::EmergencyStop) => {
            (ModuleState::Stopped, Some(EMERGENCY_STOP_ERROR.to_owned()))
        }
        (true, BackendState::Starting) => (ModuleState::Starting, None),
        (true, BackendState::Stopped) => (ModuleState::Stopped, s.error.clone()),
        (true, BackendState::Restarting | BackendState::Quarantined) => (
            ModuleState::Failed,
            s.module.quarantined.clone().or_else(|| s.error.clone()).or_else(|| Some("restarting".to_owned())),
        ),
    };
    let m = &s.module.manifest;
    ModuleInfo {
        id: m.id.clone(),
        kind: ModuleKind::External,
        enabled,
        state,
        requires: m.requires.clone(),
        required_by,
        areas: Vec::new(),
        version: m.version.clone(),
        name: Some(m.name.clone()),
        description: Some(m.description.clone()).filter(|d| !d.is_empty()),
        error,
    }
}

/// Installed external modules (empty, logged, when the store fails).
pub async fn installed(services: &Services) -> Vec<ExternalModuleStatus> {
    match services.external_modules.host.list().await {
        Ok(list) => list,
        Err(e) => {
            tracing::error!(error = %e, "could not list external modules");
            Vec::new()
        }
    }
}

/// Every module: the core and built-in ones ([`crate::modules::ModuleRegistry::list`])
/// with the external modules that require them, then the external modules.
pub async fn all_modules(services: &Services) -> Vec<ModuleInfo> {
    let external = installed(services).await;
    let mut out = services.modules.list();
    let dependents = |id: &str| -> Vec<String> {
        external
            .iter()
            .filter(|e| e.module.manifest.requires.iter().any(|r| r == id))
            .map(|e| e.module.manifest.id.clone())
            .collect()
    };
    for info in &mut out {
        info.required_by.extend(dependents(&info.id));
    }
    for e in &external {
        let mut info = info_of(e, dependents(&e.module.manifest.id));
        // Enabled but waiting for a disabled (or unknown) built-in module: it cannot run.
        if info.enabled && !matches!(e.state, BackendState::Quarantined) {
            let blocked = blocked_by(services, e);
            if !blocked.is_empty() {
                info.state = ModuleState::Failed;
                info.error = Some(format!("waiting for disabled module(s): {}", blocked.join(", ")));
            }
        }
        out.push(info);
    }
    out
}

/// Built-in modules required by `status` that are not enabled.
///
/// # Errors
/// An unknown built-in requirement.
pub fn missing_builtin_requirements(
    services: &Services,
    status: &ExternalModuleStatus,
) -> Result<Vec<String>, RpcError> {
    let mut missing = Vec::new();
    for r in status.module.manifest.requires.iter().filter(|r| !r.contains('.')) {
        if m::spec(r).is_none() && r != m::CORE_ID {
            return Err(RpcError::conflict(format!(
                "module `{}` requires `{r}`, which is not a module of this Orkestr",
                status.module.manifest.id
            ))
            .with_data(serde_json::json!({ "module": status.module.manifest.id, "requires": [r] })));
        }
        if r != m::CORE_ID && !services.modules.is_enabled(r) {
            missing.push(r.clone());
        }
    }
    Ok(missing)
}

/// Enabled external modules that require one of `ids`.
pub async fn enabled_dependents(services: &Services, ids: &[&str]) -> Vec<String> {
    installed(services)
        .await
        .into_iter()
        .filter(|e| e.module.enabled && e.module.manifest.requires.iter().any(|r| ids.contains(&r.as_str())))
        .map(|e| e.module.manifest.id)
        .collect()
}

/// Checks one call of a module connection (or of a module UI through
/// `modules.call`): `events.replay` never; with a token the live token's grant
/// (`TokenRegistry::authorize`), without one the installed grant
/// (`ModuleGrant::check_method`).
///
/// # Errors
/// `forbidden` with data `{ module, method, reason }`.
pub fn authorize_call(services: &Services, mp: &ModulePrincipal, method: &str) -> Result<(), RpcError> {
    let denial = if method == "events.replay" {
        Some(Denial::Privileged)
    } else {
        let result = match &mp.token {
            Some(token) => services.external_modules.tokens().authorize(token, method).map(|_| ()),
            None => mp.grant.check_method(method),
        };
        result.err()
    };
    match denial {
        None => Ok(()),
        Some(d) => Err(RpcError::forbidden(format!("module `{}` may not call `{method}`: {d}", mp.module_id))
            .with_data(serde_json::json!({ "module": mp.module_id, "method": method, "reason": denial_code(d) }))),
    }
}

fn denial_code(d: Denial) -> &'static str {
    match d {
        Denial::InvalidToken => "invalid_token",
        Denial::UnknownMethod => "unknown_method",
        Denial::ForbiddenArea => "forbidden_area",
        Denial::Privileged => "privileged",
        Denial::NotGranted => "not_granted",
    }
}

/// Methods not audited when allowed (high volume, scoped to the module itself).
const QUIET_METHODS: &[&str] =
    &["modules.respond", "modules.log", "modules.emit", "modules.status", "modules.statusItem"];

/// Audits a module call: every refusal and every allowed call that is not a
/// read (reads and self-service traffic only go to the debug log).
pub async fn audit_call(ctx: &RpcContext, mp: &ModulePrincipal, method: &str, denied: Option<&RpcError>) {
    let read =
        orkestr_protocol::policy_for(method).is_some_and(|p| p.rate_class == orkestr_protocol::policy::RateClass::Read);
    if denied.is_none() && (read || QUIET_METHODS.contains(&method)) {
        tracing::debug!(module = %mp.module_id, %method, "module call");
        return;
    }
    let outcome = if denied.is_some() { AuditOutcome::Denied } else { AuditOutcome::Allowed };
    let mut details = serde_json::json!({
        "module": mp.module_id,
        "via": if mp.token.is_some() { "backend" } else { "ui" },
    });
    if let Some(e) = denied {
        details["error"] = Value::String(e.message.clone());
    }
    ctx.services
        .security
        .audit
        .record(
            NewAudit::new(Actor::System, method.to_owned(), format!("module:{}", mp.module_id), outcome)
                .details(details),
        )
        .await;
}

/// Whether `event` may go to a connection of `principal` (module invoke
/// requests only to their module; module events never to other modules or
/// remote devices; module connections get only granted kinds).
#[must_use]
pub fn event_visible(tokens: &TokenRegistry, principal: &Principal, event: &Event) -> bool {
    match principal {
        Principal::Local => !matches!(event.kind, EventKind::ModuleInvoke(_)),
        Principal::Remote(rp) => {
            !matches!(
                event.kind,
                EventKind::ModuleInvoke(_)
                    | EventKind::ModuleEmitted(_)
                    | EventKind::ModuleLog(_)
                    | EventKind::ModuleStatusItem(_)
            ) && crate::remote::authz::event_visible(rp, event)
        }
        Principal::Module(mp) => {
            let live = mp.token.as_deref().is_none_or(|t| tokens.grant(t).is_some());
            match &event.kind {
                EventKind::ModuleInvoke(p) => live && p.module_id == mp.module_id,
                // Module output for the app only (even with an `events: *` grant).
                EventKind::ModuleEmitted(_) | EventKind::ModuleLog(_) | EventKind::ModuleStatusItem(_) => false,
                kind => match &mp.token {
                    Some(t) => tokens.authorize_event(t, kind.name()).is_ok(),
                    None => mp.grant.allows_event(kind.name()),
                },
            }
        }
    }
}

/// The module principal of a self-service call.
///
/// # Errors
/// `forbidden` for anyone but a module connection.
pub fn require_module<'a>(ctx: &'a RpcContext, method: &str) -> Result<&'a ModulePrincipal, RpcError> {
    match &ctx.principal {
        Principal::Module(mp) => Ok(mp),
        _ => Err(RpcError::forbidden(format!("{method} is only available to module connections"))),
    }
}

/// `modules.log` line of a module.
pub fn log_line(services: &Services, module_id: &str, p: &m::ModuleLogParams) {
    let text: String = p.message.chars().take(MAX_LOG_CHARS).collect();
    let (stream, line) = match p.level {
        m::ModuleLogLevel::Info => (LogStream::Stdout, text),
        m::ModuleLogLevel::Warn => (LogStream::Stderr, format!("[warn] {text}")),
        m::ModuleLogLevel::Error => (LogStream::Stderr, format!("[error] {text}")),
    };
    services.external_modules.host.append_log(module_id, stream, line);
}

/// A grant for the UI of an installed module (`modules.call`).
#[must_use]
pub fn ui_principal(status: &ExternalModuleStatus) -> ModulePrincipal {
    let grant = Arc::new(ModuleGrant::from_manifest(&status.module.manifest));
    ModulePrincipal { module_id: status.module.manifest.id.clone(), grant, token: None }
}
