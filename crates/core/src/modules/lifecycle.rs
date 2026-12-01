//! Start / stop of the built-in modules' background work.
//!
//! [`boot`] starts every enabled module once the RPC router exists; a
//! disabled module starts nothing (no bridges, loops, timers, processes).
//! `modules.setEnabled` calls [`apply`] to start / stop modules while the core
//! runs. Every module gets a [`CancellationToken`] (child of the core's
//! shutdown token) that its loops watch; stopping cancels it and stops the
//! module's processes / sessions through the service's own stop method.
//!
//! Modules whose services are one-shot (`monitor`, `detective`, `cluster`:
//! their wiring / loops can be started once per process) start on the fly once;
//! re-enabling them after a stop reports `restartRequired`. `plugins` cannot
//! be unwired from the agent runtime while running: disabling it kills the
//! running plugin calls and reports `restartRequired`.
//!
//! Passive event forwarders of a module (Claude Code / Codex / LSP bridges:
//! idle tasks awaiting a channel nobody sends on while the module is off) are
//! spawned on the module's first start and then kept.

use std::sync::Arc;
use std::time::Duration;

use orkestr_extensions::lsp::LspEvent;
use orkestr_providers::claude_code_session::SessionEvent;
use orkestr_providers::codex_app::hub::HubEvent;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::Change;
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
    /// Claude Code session events (taken on the first start).
    pub claude_rx: Option<mpsc::Receiver<SessionEvent>>,
    /// Codex hub events (taken on the first start).
    pub codex_rx: Option<mpsc::UnboundedReceiver<HubEvent>>,
    /// Language-server events (taken on the first start).
    pub lsp_rx: Option<mpsc::Receiver<LspEvent>>,
    /// The concrete sync engine (its retry loop).
    pub sync_engine: Option<orkestr_sync::DefaultSyncEngine>,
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
fn restartable(id: &str) -> bool {
    !matches!(id, "monitor" | "detective" | "cluster" | "plugins")
}

/// Starts every enabled module (call once, after the router exists).
pub async fn boot(services: &Arc<Services>, boot: Boot) {
    *services.modules.boot.lock() = Some(boot);
    for id in services.modules.enabled_ids() {
        start(services, id).await;
    }
    services.modules.mark_booted();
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
    let reg = &services.modules;
    if reg.is_active(id) {
        reg.clear_error(id);
        return;
    }
    if reg.started_once(id) && !restartable(id) {
        tracing::info!(module = id, "module enabled again: takes effect after a restart");
        return;
    }
    let Some(token) = reg.boot.lock().as_ref().map(|b| b.shutdown.child_token()) else {
        // not booted (unit tests of the registry): nothing to start
        return;
    };
    match start_module(services, id, &token).await {
        Ok(tasks) => {
            reg.set_started(id, token);
            reg.note_tasks(id, tasks);
            tracing::info!(module = id, tasks, "module started");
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
    match stop_module(services, id).await {
        Stopped::Clean => {
            reg.set_stopped(id);
            tracing::info!(module = id, "module stopped");
        }
        Stopped::NeedsRestart => tracing::info!(module = id, "module disabled: stops after a restart"),
    }
}

/// Starts module `id`; returns how many background tasks it spawned.
#[allow(clippy::too_many_lines)]
async fn start_module(services: &Arc<Services>, id: &str, token: &CancellationToken) -> Result<u64, String> {
    let s = services;
    let auto_register = s.modules.boot.lock().as_ref().is_some_and(|b| b.auto_register);
    let tasks = match id {
        "claudeCode" => {
            let mut n = 0;
            if let Some(rx) = take(s, |b| b.claude_rx.take()) {
                crate::claude_code::spawn_bridge(Arc::clone(s), rx);
                n += 1;
            }
            if auto_register {
                crate::claude_engine::spawn_auto_register(Arc::clone(s));
                n += 1;
            }
            n
        }
        "codex" => {
            let mut n = 1;
            if let Some(rx) = take(s, |b| b.codex_rx.take()) {
                crate::codex::spawn_bridge(Arc::clone(s), rx);
                n += 1;
            }
            crate::engines::spawn_balancer(Arc::clone(s), token.clone());
            if auto_register {
                crate::codex::spawn_auto_register(Arc::clone(s));
                n += 1;
            }
            n
        }
        "computer" => {
            if !s.modules.started_once("computer") {
                // AI planner over the provider stack + Start-menu index.
                crate::rpc::computer::install(s);
                s.cursor_factory.attach(s);
                // Cursor mode speaks in the Jarvis manner with the configured address.
                crate::rpc::jarvis::install_cursor_phrases(s);
                2
            } else {
                s.computer.refresh_apps();
                1
            }
        }
        "vscode" => {
            if s.modules.started_once("vscode") {
                0
            } else {
                // bridge status / signals watchers + the idle auto-stop timer
                s.vscode.spawn_background();
                3
            }
        }
        "editorExtensions" => {
            let mut n = 1;
            if let Some(rx) = take(s, |b| b.lsp_rx.take()) {
                crate::rpc::lsp::spawn_forwarder(rx, s.events.clone());
                n += 1;
            }
            crate::rpc::lsp::spawn_reaper(s.lsp.clone(), token.clone());
            n
        }
        "monitor" => {
            crate::ecosystem::start_monitor(s).await?;
            1
        }
        "detective" => {
            crate::rpc::detective::install(s).await;
            1
        }
        "remote" => {
            if s.remote.is_attached() {
                s.remote.resume();
            } else {
                let runner = s.modules.boot.lock().as_ref().map(|b| Arc::clone(&b.remote_runner));
                let shutdown = s.modules.boot.lock().as_ref().map(|b| b.shutdown.clone());
                let (Some(runner), Some(shutdown)) = (runner, shutdown) else { return Err("not booted".into()) };
                // Remote access (Phase 4): device registry + CIK, re-dial the tunnel when enabled.
                s.remote
                    .attach(
                        &s.paths.data_dir,
                        s.events.clone(),
                        Arc::clone(&s.security.audit),
                        runner,
                        shutdown,
                        s.version.clone(),
                    )
                    .map_err(|e| format!("cannot load the core identity key: {e}"))?;
            }
            // Web Push (Phase 4, ADR-0036): event → push loop.
            crate::remote::push::spawn_loop(s, token.clone());
            2
        }
        "sync" => {
            let engine = s.modules.boot.lock().as_ref().and_then(|b| b.sync_engine.clone());
            match engine {
                Some(engine) => {
                    // Offline queue (§8): retry pending uploads / failed rounds.
                    let stop = token.clone();
                    tokio::spawn(async move {
                        tokio::select! {
                            () = engine.run_retry_loop(Duration::from_secs(30)) => {}
                            () = stop.cancelled() => {}
                        }
                    });
                    1
                }
                None => 0,
            }
        }
        "cluster" => {
            // Multi-node (Phase 6): registry ↔ jobs ↔ blobs ↔ models (needs the
            // CIK of `remote`), then heartbeats to enrolled workers.
            let router = s.modules.boot.lock().as_ref().map(|b| Arc::clone(&b.router));
            let Some(router) = router else { return Err("not booted".into()) };
            crate::nodes::wiring::wire(s, router, token);
            crate::nodes::heartbeat::spawn(Arc::clone(s), token.clone());
            2
        }
        "plugins" => {
            let router = s.modules.boot.lock().as_ref().map(|b| Arc::clone(&b.router));
            let Some(router) = router else { return Err("not booted".into()) };
            crate::plugin_tools::wire(s, router).await;
            1
        }
        "architecture" => {
            // Architecture Map: debounced incremental refresh after file changes (§21).
            orkestr_insight::arch::spawn_auto_refresh(
                s.architecture.clone(),
                s.events.clone(),
                Arc::clone(&s.projects),
                orkestr_insight::arch::AutoRefreshConfig::default(),
                token.clone(),
            );
            1
        }
        "benchmarks" => {
            // Benchmarks + router statistics + context-index invalidation (Phase 2).
            crate::benchmarks::spawn_collector(Arc::clone(s), token.clone());
            1
        }
        // no background work of their own
        "voice" | "deploy" | "marketplace" | "dashboards" => 0,
        other => return Err(format!("unknown module `{other}`")),
    };
    Ok(tasks)
}

/// Stops module `id` (its token is cancelled by the caller on `Clean`).
async fn stop_module(services: &Arc<Services>, id: &str) -> Stopped {
    let s = services;
    let wait = Duration::from_secs(5);
    match id {
        "claudeCode" => s.claude.manager.shutdown(wait).await,
        "codex" => {
            s.codex.stop_sessions(None).await;
        }
        "computer" => {
            let _ = s.cursor.stop("module disabled").await;
            let _ = s.computer.stop().await;
        }
        "voice" => s.voice.stop_whisper().await,
        "vscode" => {
            if let Err(e) = s.vscode.stop().await {
                tracing::warn!(error = %e, "could not stop the VS Code server");
            }
        }
        "editorExtensions" => s.lsp.shutdown(wait).await,
        "deploy" => s.deploy.shutdown().await,
        "monitor" => s.monitor.shutdown(),
        "detective" => s.detective.shutdown().await,
        "remote" => {
            s.remote.suspend();
        }
        "plugins" => {
            // plugin tools stay registered with the agent runtime until a restart
            let _ = s.plugins.kill(None, "module disabled").await;
            return Stopped::NeedsRestart;
        }
        // token-only loops (sync, cluster, architecture, benchmarks) / nothing
        _ => {}
    }
    Stopped::Clean
}

fn take<T>(s: &Services, f: impl FnOnce(&mut Boot) -> Option<T>) -> Option<T> {
    s.modules.boot.lock().as_mut().and_then(f)
}
