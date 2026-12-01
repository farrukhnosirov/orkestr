//! Built-in module API (Orkestr 2.0, stage 3: separate builds).
//!
//! An optional part of the product (voice, the computer assistant, …) lives
//! in its own crate `crates/modules/<id>` (`orkestr-mod-<id>`) that depends on
//! this crate and on its domain crate; the core never depends on it. The
//! module implements [`Module`]; the build crate (`orkestr-app`) hands every
//! module to [`crate::start_with`], which
//!
//! 1. checks the module against the catalogue
//!    ([`orkestr_protocol::methods::modules::CATALOG`]: id, RPC areas),
//! 2. registers its method policies process-wide
//!    ([`orkestr_protocol::policy::register_module_methods`]) so
//!    `policy_for` (remote authorization, module tokens, widgets, plugins)
//!    knows them,
//! 3. adds its migrations after the core's, registers its RPC handlers
//!    (always — the module gate of the dispatcher refuses them while the
//!    module is disabled),
//! 4. starts it through [`Module::start`] when it is enabled (at boot or
//!    later via `modules.setEnabled`) and stops it through [`Module::stop`].
//!
//! Lazy creation: a module builds its service in `start` and publishes it in
//! the typed [`ServiceMap`] ([`ModuleCtx::provide`]); while the module is off
//! the service does not exist. Handlers find it with
//! [`require_service`]; other modules find it by type
//! ([`ModuleCtx::service`]) — never through a crate dependency on the module.
//! Cross-module reactions go through the hooks of the trait
//! ([`Module::on_module_started`], [`Module::on_emergency_stop`], …).

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use orkestr_protocol::policy::ModuleMethod;
use orkestr_protocol::RpcError;
use parking_lot::RwLock;
use tokio_util::sync::CancellationToken;

use crate::recovery::RecoveryHook;
use crate::rpc::RpcRouter;
use crate::services::Services;

/// Result of [`Module::stop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleStop {
    /// Background work stopped; the module may start again later.
    Clean,
    /// Still (partly) running until the core restarts (`restartRequired`).
    NeedsRestart,
}

/// A built-in module linked into the build (see the module docs).
#[async_trait]
pub trait Module: Send + Sync + 'static {
    /// Catalogue id (`voice`, `computer`, …).
    fn id(&self) -> &'static str;

    /// Registers the RPC handlers of the module (called once per core, for
    /// enabled and disabled modules alike).
    fn register_rpc(&self, router: &mut RpcRouter);

    /// Every method of the module with its access policy (TS generation,
    /// authorization). Must list exactly the methods of [`Self::register_rpc`].
    fn methods(&self) -> Vec<ModuleMethod>;

    /// Database migrations of the module (applied after the core's, in the
    /// order the modules are linked; never reorder, never edit an applied one).
    fn migrations(&self) -> Vec<orkestr_storage::Migration> {
        Vec::new()
    }

    /// Whether the module can start again after a stop in the same process
    /// (`false` → re-enabling reports `restartRequired`).
    fn restartable(&self) -> bool {
        true
    }

    /// Creates the module's services and starts its background work (watch
    /// [`ModuleCtx::token`]). Returns how many background tasks it started.
    ///
    /// # Errors
    /// The module cannot start (it is reported as `failed`).
    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String>;

    /// Stops the module's processes / sessions and drops its services. The
    /// module token is cancelled after a [`ModuleStop::Clean`] stop.
    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        let _ = ctx;
        ModuleStop::Clean
    }

    /// *Stop All AI* (emergency stop) while the module runs; returns how many
    /// runs / sessions it stopped.
    async fn on_emergency_stop(&self, services: &Services) -> usize {
        let _ = services;
        0
    }

    /// Project-scoped stop (`emergency.stopProject`, `projects.delete
    /// {stopWork}`) while the module runs; returns how many runs / sessions
    /// of the project it stopped.
    async fn stop_project(&self, services: &Services, project: orkestr_domain::ProjectId) -> usize {
        let _ = (services, project);
        0
    }

    /// Live work of the module in a project that blocks deleting it
    /// (`projects.delete`): `(key, count)` pairs, e.g. `("claudeSessions", 2)`;
    /// the key also names the work in the conflict message / data.
    fn project_work(&self, services: &Services, project: orkestr_domain::ProjectId) -> Vec<(&'static str, usize)> {
        let _ = (services, project);
        Vec::new()
    }

    /// A project was deleted (metadata only): drop per-project state
    /// (language servers, …).
    async fn on_project_deleted(&self, services: &Services, project: orkestr_domain::ProjectId) {
        let _ = (services, project);
    }

    /// Crash-recovery hooks of the module (run after an unclean shutdown when
    /// the module is enabled; give them [`RecoveryHook::module`] = the id).
    fn recovery_hooks(&self) -> Vec<Arc<dyn RecoveryHook>> {
        Vec::new()
    }

    /// Graceful core shutdown while the module runs (kill process trees,
    /// never orphan them).
    async fn shutdown(&self, ctx: &ModuleCtx) {
        let _ = ctx;
    }

    /// Another module (`other`) has just started while this one runs: wire
    /// cross-module features (e.g. voice phrases for the cursor mode of
    /// `computer`). Modules start concurrently at boot, so this may also be
    /// called for a module whose service `start` already found: keep it
    /// idempotent. A module that starts later finds the running ones in its
    /// own [`Self::start`] through [`ModuleCtx::service`].
    async fn on_module_started(&self, ctx: &ModuleCtx, other: &'static str) {
        let _ = (ctx, other);
    }
}

impl std::fmt::Debug for dyn Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Module").field("id", &self.id()).finish_non_exhaustive()
    }
}

/// Type-keyed map of the services modules publish (`Services::module_services`).
#[derive(Default)]
pub struct ServiceMap {
    inner: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl std::fmt::Debug for ServiceMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceMap").field("len", &self.inner.read().len()).finish()
    }
}

impl ServiceMap {
    /// Publishes `service` (replacing one of the same type).
    pub fn insert<T: Send + Sync + 'static>(&self, service: Arc<T>) -> Option<Arc<T>> {
        self.inner.write().insert(TypeId::of::<T>(), service).and_then(|old| old.downcast::<T>().ok())
    }

    /// The published service of type `T`.
    #[must_use]
    pub fn get<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.inner.read().get(&TypeId::of::<T>()).cloned().and_then(|s| s.downcast::<T>().ok())
    }

    /// Withdraws the service of type `T`.
    pub fn remove<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.inner.write().remove(&TypeId::of::<T>()).and_then(|s| s.downcast::<T>().ok())
    }
}

/// The service `T` of `module` for an RPC handler.
///
/// # Errors
/// `conflict` with data `{ module }` when the module does not run (it failed
/// to start, or is being stopped); a disabled module never gets here (the
/// dispatcher answers `module_disabled`).
pub fn require_service<T: Send + Sync + 'static>(
    services: &Services,
    module: &'static str,
) -> Result<Arc<T>, RpcError> {
    services.module_services.get::<T>().ok_or_else(|| {
        RpcError::conflict(format!("module `{module}` is not running"))
            .with_data(serde_json::json!({ "module": module }))
    })
}

/// What a module gets from the core when it starts / stops / reacts.
#[derive(Clone)]
pub struct ModuleCtx {
    id: &'static str,
    services: Arc<Services>,
    token: CancellationToken,
}

impl std::fmt::Debug for ModuleCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleCtx").field("id", &self.id).finish_non_exhaustive()
    }
}

impl ModuleCtx {
    pub(crate) fn new(id: &'static str, services: Arc<Services>, token: CancellationToken) -> Self {
        Self { id, services, token }
    }

    /// The module id.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The core services (db, events, security, settings, paths, platform,
    /// providers, tasks, …). Prefer the narrow accessors below.
    #[must_use]
    pub fn services(&self) -> &Arc<Services> {
        &self.services
    }

    /// A weak handle for long-lived callbacks owned by the module's services
    /// (no reference cycle core → module service → core).
    #[must_use]
    pub fn weak_services(&self) -> Weak<Services> {
        Arc::downgrade(&self.services)
    }

    /// Database.
    #[must_use]
    pub fn db(&self) -> &orkestr_storage::Db {
        &self.services.db
    }

    /// Event bus.
    #[must_use]
    pub fn events(&self) -> &orkestr_events::EventBus {
        &self.services.events
    }

    /// Security subsystem (permissions, approvals, secrets, audit, emergency).
    #[must_use]
    pub fn security(&self) -> &Arc<orkestr_security::Security> {
        &self.services.security
    }

    /// Application settings.
    #[must_use]
    pub fn settings(&self) -> &Arc<crate::settings_store::SettingsStore> {
        &self.services.settings
    }

    /// Resolved paths (`data_dir`, `config_dir`, …).
    #[must_use]
    pub fn paths(&self) -> &orkestr_platform::Paths {
        &self.services.paths
    }

    /// Platform adapter.
    #[must_use]
    pub fn platform(&self) -> &Arc<dyn orkestr_platform::PlatformAdapter> {
        &self.services.platform
    }

    /// The connection logic of the core for one remote session (the `remote`
    /// module's tunnel runs it per E2E stream); `None` before the core booted.
    #[must_use]
    pub fn remote_session_runner(&self) -> Option<crate::remote::SessionRunner> {
        self.services.modules.boot.lock().as_ref().map(|b| Arc::clone(&b.remote_runner))
    }

    /// The core's shutdown token (outlives module restarts; for engines a
    /// module keeps across stop / start). Prefer [`Self::token`].
    #[must_use]
    pub fn core_token(&self) -> CancellationToken {
        self.services.modules.boot.lock().as_ref().map_or_else(|| self.token.clone(), |b| b.shutdown.clone())
    }

    /// Cancelled when the module stops or the core shuts down.
    #[must_use]
    pub fn token(&self) -> &CancellationToken {
        &self.token
    }

    /// Whether the host asked to register the subscription CLIs (Claude
    /// Code, Codex) as providers on start and to open the browser for their
    /// sign-ins (`CoreConfig::claude_auto_register`; off in tests).
    #[must_use]
    pub fn auto_register(&self) -> bool {
        self.services.modules.boot.lock().as_ref().is_some_and(|b| b.auto_register)
    }

    /// The boot RPC router: core methods **and** those of every linked module
    /// (for modules that dispatch methods of other areas: plugin `RpcRead`
    /// host calls, the detective's monitor / deploy reads). `None` before
    /// the core has booted its modules.
    #[must_use]
    pub fn router(&self) -> Option<Arc<RpcRouter>> {
        self.services.modules.boot.lock().as_ref().map(|b| Arc::clone(&b.router))
    }

    /// Whether module `id` runs in this process (the core: `true`).
    #[must_use]
    pub fn is_active(&self, id: &str) -> bool {
        self.services.modules.is_active(id)
    }

    /// Publishes a service of this module (handlers and other modules find it by type).
    pub fn provide<T: Send + Sync + 'static>(&self, service: Arc<T>) {
        self.services.module_services.insert(service);
    }

    /// A service published by this or another running module.
    #[must_use]
    pub fn service<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.services.module_services.get::<T>()
    }

    /// Withdraws a service of this module (on stop).
    pub fn withdraw<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        self.services.module_services.remove::<T>()
    }

    /// Spawns background work that ends when the module stops.
    pub fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let token = self.token.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = fut => {}
                () = token.cancelled() => {}
            }
        });
    }
}

/// Checks a module against the catalogue and registers its method policies
/// process-wide (called by [`crate::start_with`] for every linked module).
///
/// # Errors
/// Unknown id, a method outside the module's catalogue areas, a method that
/// is not `area.verb`, or a policy conflict.
pub fn validate_and_register(module: &dyn Module) -> Result<(), String> {
    use orkestr_protocol::methods::modules as cat;
    let id = module.id();
    let Some(spec) = cat::spec(id) else {
        return Err(format!("module `{id}` is not in the built-in catalogue"));
    };
    let methods = module.methods();
    for m in &methods {
        let name = m.name();
        if !orkestr_protocol::methods::is_valid_method_name(name) {
            return Err(format!("module `{id}`: bad method name `{name}`"));
        }
        if cat::module_of_method(name).map(|s| s.id) != Some(spec.id) {
            return Err(format!("module `{id}`: `{name}` is outside its catalogue areas {:?}", spec.areas));
        }
    }
    orkestr_protocol::policy::register_module_methods(spec.id, &methods)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_map_is_typed() {
        let map = ServiceMap::default();
        assert!(map.get::<String>().is_none());
        map.insert(Arc::new("a".to_owned()));
        map.insert(Arc::new(7_u32));
        assert_eq!(map.get::<String>().as_deref().map(String::as_str), Some("a"));
        assert_eq!(map.get::<u32>().as_deref(), Some(&7));
        assert_eq!(map.insert(Arc::new("b".to_owned())).as_deref().map(String::as_str), Some("a"));
        assert_eq!(map.remove::<u32>().as_deref(), Some(&7));
        assert!(map.get::<u32>().is_none());
    }
}
