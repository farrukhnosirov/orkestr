//! # orkestr-mod-claude-code
//!
//! Built-in module `claudeCode` (catalogue areas `claudeCode`,
//! `claudeEngine`; Orkestr 2.0 stage 3): the Claude Code panel over the
//! official `claude` CLI (`claudeCode.*`) and Claude Code as Orkestr's engine
//! (`claudeEngine.*`: provider, routing, sub-agents), on top of the core
//! module API ([`orkestr_core::Module`]).
//!
//! * The [`ClaudeCodeService`] (session supervisor, binary / login cache,
//!   chat labels, plan usage) exists only while the module runs:
//!   [`ClaudeCodeModule`] creates it in `start` with the event bridge and —
//!   when the host asks for it — the provider auto-registration, and stops
//!   every session (process trees) in `stop`.
//! * Other modules use Claude Code through
//!   [`orkestr_core::agent_engines::ClaudeEngine`], published in the service
//!   map while the module runs (the parallel engines of `codex`, cursor mode
//!   of `computer`) — never through a crate dependency on this one.
//! * The native Claude Code extension's binary is found through the enabled
//!   editor extensions (the `editorExtensions` module's service, by type) and
//!   the VS Code server's extensions folder (a path; the `vscode` module need
//!   not run).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod engine;
pub mod methods;
pub mod rpc;
pub mod service;

use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use orkestr_core::agent_engines::{ClaudeEngine, ClaudeEngineHandle};
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_domain::{ProjectId, ProviderId};
use orkestr_protocol::methods::claude_code::{ClaudeCodeStatus, ClaudePlanUsage};
use orkestr_protocol::methods::claude_engine::ClaudeEngineStatus;
use orkestr_protocol::policy::ModuleMethod;
use orkestr_providers::claude_code_session::ClaudeSessionManager;
pub use service::ClaudeCodeService;

/// Catalogue id.
pub const ID: &str = "claudeCode";

/// How long stopping waits for the sessions' processes to exit.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// The `claudeCode` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct ClaudeCodeModule;

impl ClaudeCodeModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

/// Folders of the enabled editor extensions (where the native Claude Code
/// extension keeps its binary); empty while `editorExtensions` is off.
pub async fn ext_dirs(services: &Services) -> Vec<(String, PathBuf)> {
    match services.module_service::<orkestr_extensions::ExtensionService>() {
        Some(e) => e.enabled_dirs().await.unwrap_or_default(),
        None => Vec::new(),
    }
}

/// Claude Code for the other modules ([`ClaudeEngine`]).
struct Engine {
    services: Weak<Services>,
    claude: Arc<ClaudeCodeService>,
}

#[async_trait]
impl ClaudeEngine for Engine {
    async fn cli_status(&self, refresh: bool) -> ClaudeCodeStatus {
        let exts = match self.services.upgrade() {
            Some(s) => ext_dirs(&s).await,
            None => Vec::new(),
        };
        self.claude.status(exts, refresh).await
    }

    fn cached_binary(&self) -> Option<PathBuf> {
        self.claude.cached_binary()
    }

    async fn engine_status(&self, refresh: bool) -> ClaudeEngineStatus {
        match self.services.upgrade() {
            Some(s) => engine::status(&s, &self.claude, refresh).await,
            None => ClaudeEngineStatus {
                installed: false,
                signed_in: false,
                subscription: None,
                provider_id: None,
                manager_on_claude: false,
                roles_on_claude: 0,
                reason: Some("the core is shutting down".into()),
                model: engine::DEFAULT_MODEL.into(),
            },
        }
    }

    async fn ensure_provider(&self, refresh: bool) -> Result<ProviderId, String> {
        let s = self.services.upgrade().ok_or("the core is shutting down")?;
        engine::ensure_provider(&s, &self.claude, refresh).await
    }

    async fn plan_usage(&self) -> ClaudePlanUsage {
        let exts = match self.services.upgrade() {
            Some(s) => ext_dirs(&s).await,
            None => Vec::new(),
        };
        let program = self.claude.binary(exts).await;
        self.claude.usage(None, program, false).await
    }
}

#[async_trait]
impl Module for ClaudeCodeModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::claude_code::register(router);
        rpc::claude_engine::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        // One official `claude` process per chat session.
        let (tx, rx) = tokio::sync::mpsc::channel(4096);
        let manager = ClaudeSessionManager::new(
            tx,
            Arc::new(service::GuardPolicy::new(Arc::clone(ctx.security()))),
            Arc::new(orkestr_platform::NativeProcessControl),
        );
        let data_dir = &ctx.paths().data_dir;
        // The VS Code server's extensions folder (Orkestr's Claude Code extension;
        // `orkestr_vscode_host::install::Layout::extensions_dir`).
        let vscode_extensions = data_dir.join("vscode-server").join("extensions");
        let claude = Arc::new(ClaudeCodeService::new(manager, data_dir, vscode_extensions));
        ctx.spawn(service::run_bridge(Arc::clone(ctx.services()), Arc::clone(&claude), rx));
        let mut tasks = 1;
        if ctx.auto_register() {
            // Registers the provider shortly after start.
            let (services, claude) = (Arc::clone(ctx.services()), Arc::clone(&claude));
            ctx.spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                match engine::ensure_provider(&services, &claude, false).await {
                    Ok(id) => tracing::info!(provider = %id, "Claude Code provider ready"),
                    Err(reason) => tracing::info!(%reason, "Claude Code provider not registered"),
                }
            });
            tasks += 1;
        }
        let handle = Engine { services: ctx.weak_services(), claude: Arc::clone(&claude) };
        ctx.provide(Arc::new(ClaudeEngineHandle(Arc::new(handle))));
        ctx.provide(claude);
        Ok(tasks)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<ClaudeEngineHandle>();
        if let Some(claude) = ctx.withdraw::<ClaudeCodeService>() {
            claude.manager.shutdown(STOP_WAIT).await;
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        // the sessions' tokens are children of the emergency root too
        services.module_service::<ClaudeCodeService>().map_or(0, |c| c.manager.stop_all())
    }

    async fn stop_project(&self, services: &Services, project: ProjectId) -> usize {
        services.module_service::<ClaudeCodeService>().map_or(0, |c| c.manager.stop_project(project))
    }

    fn project_work(&self, services: &Services, project: ProjectId) -> Vec<(&'static str, usize)> {
        let live = services
            .module_service::<ClaudeCodeService>()
            .map_or(0, |c| c.manager.list(Some(project)).iter().filter(|i| !i.state.is_final()).count());
        vec![("claudeSessions", live)]
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(claude) = ctx.service::<ClaudeCodeService>() {
            claude.manager.shutdown(STOP_WAIT).await;
        }
    }
}
