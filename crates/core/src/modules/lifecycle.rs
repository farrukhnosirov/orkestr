//! Start / stop of the built-in modules' background work.
//!
//! [`boot`] starts every enabled module once the RPC router exists; a
//! disabled module starts nothing (no bridges, loops, timers, processes).
//! Boot runs in the background: the core serves `/health` and the core
//! methods at once, the enabled modules start concurrently (a module waits
//! only for the modules it requires) and report `starting` until they are up;
//! a call of a starting module waits for it
//! ([`super::ModuleRegistry::wait_started`]).
//! `modules.setEnabled` calls [`apply`] to start / stop modules while the core
//! runs. Every module gets a [`CancellationToken`] (child of the core's
//! shutdown token) that its loops watch; stopping cancels it and stops the
//! module's processes / sessions through the service's own stop method.
//!
//! Modules whose services are one-shot (`cluster`: its wiring / loops can be
//! started once per process) start on the fly once; re-enabling them after a
//! stop reports `restartRequired`. (`monitor`, `detective` and `plugins` are
//! module crates that recreate their services on every start.)
//!
//! Module crates linked into the build (`orkestr-mod-*`,
//! [`crate::module_api::Module`]) start / stop through their trait; their
//! services exist only while they run. After a module starts, every other
//! running module crate hears about it
//! ([`crate::module_api::Module::on_module_started`]).

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::Change;
use crate::module_api::{ModuleCtx, ModuleStop};
use crate::rpc::RpcRouter;
use crate::services::Services;

/// Boot-time resources of the lifecycle (handed over by [`crate::start`]).
pub struct Boot {
    /// Core shutdown token (module tokens are its children).
    pub shutdown: CancellationToken,
    /// The RPC router (plugin host calls, node links, detective).
    pub router: Arc<RpcRouter>,
    /// Runner of remote sessions over the tunnel.
    pub remote_runner: crate::remote::SessionRunner,
    /// Register the Claude Code / Codex subscriptions as providers on start.
    pub auto_register: bool,
}

impl std::fmt::Debug for Boot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Boot").field("auto_register", &self.auto_register).finish_non_exhaustive()
    }
}

/// Result of stopping a module.
enum Stopped {
    /// Background work stopped; the module may start again later (if restartable).
    Clean,
    /// Still (partly) running until the core restarts.
    NeedsRestart,
}

/// Whether a module can start again after being stopped in the same process.
fn restartable(services: &Services, id: &str) -> bool {
    match services.modules.module(id) {
        Some(m) => m.restartable(),
        None => !matches!(id, "cluster"),
    }
}

/// Graceful core shutdown of the running module crates.
pub async fn shutdown_linked(services: &Arc<Services>) {
    for m in services.modules.linked() {
        let id = m.id();
        if services.modules.is_active(id) {
            let token = services.modules.token(id).unwrap_or_default();
            m.shutdown(&ModuleCtx::new(id, Arc::clone(services), token)).await;
        }
    }
}

/// Starts every enabled module (call once, after the router exists).
///
/// The enabled modules are marked `starting` and the lock of
/// `modules.setEnabled` is taken before this returns; the returned task
/// starts them concurrently — each one after the modules it requires — and
/// marks the registry booted.
pub async fn boot(services: &Arc<Services>, boot: Boot) -> tokio::task::JoinHandle<()> {
    *services.modules.boot.lock() = Some(boot);
    let op = Arc::clone(&services.modules.op).lock_owned().await;
    let ids = services.modules.enabled_ids();
    for id in &ids {
        services.modules.set_starting(id, true);
    }
    let services = Arc::clone(services);
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        // one "done" signal per module: dependents wait for their requirements
        let done: std::collections::BTreeMap<&'static str, tokio::sync::watch::Sender<bool>> =
            ids.iter().map(|id| (*id, tokio::sync::watch::channel(false).0)).collect();
        let mut tasks = Vec::with_capacity(ids.len());
        for id in ids.iter().copied() {
            let requires: Vec<tokio::sync::watch::Receiver<bool>> = orkestr_protocol::methods::modules::spec(id)
                .map(|s| {
                    s.requires.iter().filter_map(|r| done.get(r).map(tokio::sync::watch::Sender::subscribe)).collect()
                })
                .unwrap_or_default();
            let finished = done.get(id).cloned();
            let services = Arc::clone(&services);
            tasks.push(tokio::spawn(async move {
                for mut r in requires {
                    let _ = r.wait_for(|d| *d).await;
                }
                let t = std::time::Instant::now();
                start(&services, id).await;
                tracing::debug!(module = id, ms = t.elapsed().as_millis() as u64, "module boot step done");
                if let Some(f) = finished {
                    f.send_replace(true);
                }
            }));
        }
        for t in tasks {
            if let Err(e) = t.await {
                tracing::error!(error = %e, "a module start task panicked");
            }
        }
        for id in &ids {
            // a panicked start leaves no `starting` module behind
            services.modules.set_starting(id, false);
        }
        services.modules.mark_booted();
        drop(op);
        tracing::info!(ms = started.elapsed().as_millis() as u64, modules = ids.len(), "modules started");
        crate::external_modules::publish_changed(&services, None).await;
    })
}

/// Starts / stops modules after `changes` were committed.
pub async fn apply(services: &Arc<Services>, changes: &[Change]) {
    for c in changes {
        if c.enabled {
            start(services, c.id).await;
        } else {
            stop(services, c.id).await;
        }
    }
}

async fn start(services: &Arc<Services>, id: &'static str) {
    services.modules.set_starting(id, true);
    start_inner(services, id).await;
    services.modules.set_starting(id, false);
}

async fn start_inner(services: &Arc<Services>, id: &'static str) {
    let reg = &services.modules;
    if reg.is_active(id) {
        reg.clear_error(id);
        return;
    }
    if reg.started_once(id) && !restartable(services, id) {
        tracing::info!(module = id, "module enabled again: takes effect after a restart");
        return;
    }
    let Some(token) = reg.boot.lock().as_ref().map(|b| b.shutdown.child_token()) else {
        // not booted (unit tests of the registry): nothing to start
        return;
    };
    let linked = reg.module(id);
    // module crates already up when this one began (it found their services itself)
    let up_before: Vec<&'static str> =
        reg.linked().iter().map(|m| m.id()).filter(|o| *o != id && reg.is_active(o)).collect();
    let started = match &linked {
        Some(m) => m.start(&ModuleCtx::new(id, Arc::clone(services), token.clone())).await,
        None => start_module(services, id, &token).await,
    };
    match started {
        Ok(tasks) => {
            // modules start concurrently at boot: "up" + notifications are atomic
            let _notify = reg.notify.lock().await;
            reg.set_started(id, token);
            reg.note_tasks(id, tasks);
            tracing::info!(module = id, tasks, "module started");
            if let Some(m) = &linked {
                notify_started(services, id).await;
                // and tell it about the module crates that came up while it started
                let ctx = ModuleCtx::new(id, Arc::clone(services), reg.token(id).unwrap_or_default());
                for other in reg.linked().iter().map(|o| o.id()) {
                    if other != id && !up_before.contains(&other) && reg.is_active(other) {
                        m.on_module_started(&ctx, other).await;
                    }
                }
            }
        }
        Err(e) => {
            token.cancel();
            tracing::error!(module = id, error = %e, "module failed to start");
            reg.set_failed(id, e);
        }
    }
}

async fn stop(services: &Arc<Services>, id: &'static str) {
    let reg = &services.modules;
    if !reg.is_active(id) {
        reg.clear_error(id);
        return;
    }
    let stopped = match reg.module(id) {
        Some(m) => {
            let token = reg.token(id).unwrap_or_default();
            match m.stop(&ModuleCtx::new(id, Arc::clone(services), token)).await {
                ModuleStop::Clean => Stopped::Clean,
                ModuleStop::NeedsRestart => Stopped::NeedsRestart,
            }
        }
        None => stop_module(services, id).await,
    };
    match stopped {
        Stopped::Clean => {
            reg.set_stopped(id);
            tracing::info!(module = id, "module stopped");
        }
        Stopped::NeedsRestart => tracing::info!(module = id, "module disabled: stops after a restart"),
    }
}

/// Tells the other running module crates that module crate `id` started.
async fn notify_started(services: &Arc<Services>, id: &'static str) {
    for m in services.modules.linked() {
        let other = m.id();
        if other != id && services.modules.is_active(other) {
            let token = services.modules.token(other).unwrap_or_default();
            m.on_module_started(&ModuleCtx::new(other, Arc::clone(services), token), id).await;
        }
    }
}

/// Starts module `id` whose crate is not linked into this build (core-only
/// builds, e.g. the core's own tests): every built-in module is a module crate.
async fn start_module(_services: &Arc<Services>, id: &str, _token: &CancellationToken) -> Result<u64, String> {
    Err(format!("module `{id}` is not included in this build"))
}

/// Stops module `id` whose crate is not linked (nothing runs).
async fn stop_module(_services: &Arc<Services>, _id: &str) -> Stopped {
    Stopped::Clean
}
