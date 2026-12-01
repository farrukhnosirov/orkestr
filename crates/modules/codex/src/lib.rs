//! # orkestr-mod-codex
//!
//! Built-in module `codex` (catalogue areas `codex`, `engines`; Orkestr 2.0
//! stage 3): Codex with the ChatGPT subscription (`codex.*`: installer,
//! sign-in, the panel's app-server hub, templates) and the parallel engines
//! Claude Code + Codex (`engines.*`, ADR-0047), on top of the core module API
//! ([`orkestr_core::Module`]).
//!
//! * The [`CodexService`] exists only while the module runs: [`CodexModule`]
//!   creates it in `start` (the app-server itself stays lazy — it starts on
//!   first use and stops when idle), with the event bridge, the `balanced`
//!   engines re-pointing and — when the host asks for it — the provider
//!   auto-registration; `stop` ends the sessions and the app-server.
//! * Claude Code's side of the parallel engines comes from
//!   [`orkestr_core::agent_engines::ClaudeEngine`] (published by the
//!   `claudeCode` module); while that module is off, Claude Code counts as
//!   not available. Other modules use Codex through
//!   [`orkestr_core::agent_engines::CodexEngine`].
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod engines;
pub mod methods;
pub mod rpc;
pub mod service;

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use orkestr_core::agent_engines::{CodexEngine, CodexEngineHandle};
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_domain::ProjectId;
use orkestr_protocol::methods::codex::CodexStatus;
use orkestr_protocol::policy::ModuleMethod;
pub use service::CodexService;

/// Catalogue id.
pub const ID: &str = "codex";

/// The `codex` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct CodexModule;

impl CodexModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

/// Codex for the other modules ([`CodexEngine`]).
struct Engine {
    services: Weak<Services>,
    codex: Arc<CodexService>,
}

#[async_trait]
impl CodexEngine for Engine {
    async fn status(&self, refresh: bool) -> CodexStatus {
        match self.services.upgrade() {
            Some(s) => service::status(&s, &self.codex, refresh).await,
            None => CodexStatus { error: Some("the core is shutting down".into()), ..CodexStatus::default() },
        }
    }

    fn locate(&self) -> Option<PathBuf> {
        self.codex.locate(None).map(|(p, _)| p)
    }
}

#[async_trait]
impl Module for CodexModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::methods()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        // One shared `codex app-server` for the panel (started on first use).
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut codex = CodexService::new(&ctx.paths().data_dir, tx, Arc::clone(ctx.security()));
        codex.open_browser = ctx.auto_register();
        let codex = Arc::new(codex);
        ctx.spawn(service::run_bridge(Arc::clone(ctx.services()), Arc::clone(&codex), rx));
        // `balanced` engines: re-point the roles whenever an agent starts or stops.
        ctx.spawn(engines::run_balancer(Arc::clone(ctx.services()), Arc::clone(&codex)));
        let mut tasks = 2;
        if ctx.auto_register() {
            ctx.spawn(service::auto_register(Arc::clone(ctx.services()), Arc::clone(&codex)));
            tasks += 1;
        }
        let handle = Engine { services: ctx.weak_services(), codex: Arc::clone(&codex) };
        ctx.provide(Arc::new(CodexEngineHandle(Arc::new(handle))));
        ctx.provide(codex);
        Ok(tasks)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        ctx.withdraw::<CodexEngineHandle>();
        if let Some(codex) = ctx.withdraw::<CodexService>() {
            // ends the panel sessions and the app-server
            codex.stop_sessions(None).await;
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        // one shared app server; turns run outside the emergency tokens
        match services.module_service::<CodexService>() {
            Some(codex) => codex.stop_sessions(None).await,
            None => 0,
        }
    }

    async fn stop_project(&self, services: &Services, project: ProjectId) -> usize {
        match services.module_service::<CodexService>() {
            Some(codex) => codex.stop_sessions(Some(project)).await,
            None => 0,
        }
    }

    fn project_work(&self, services: &Services, project: ProjectId) -> Vec<(&'static str, usize)> {
        let live = services.module_service::<CodexService>().map_or(0, |c| c.hub.sessions(Some(project)).len());
        vec![("codexSessions", live)]
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(codex) = ctx.service::<CodexService>() {
            codex.stop_sessions(None).await;
        }
    }
}
