//! # orkestr-mod-computer
//!
//! Built-in module `computer` (catalogue area `computer`, incl. the cursor
//! capture methods `computer.cursor*`; Orkestr 2.0 stage 3): the personal
//! computer assistant of `orkestr-computer` (ADR-0035) and cursor capture
//! mode (ADR-0050), local-only, on top of the core module API
//! ([`orkestr_core::Module`]).
//!
//! * The [`ComputerService`] and the [`CursorService`] exist only while the
//!   module runs ([`ComputerModule`] creates them in `start`, stops and drops
//!   them in `stop`); other modules find them by type (the `voice` module
//!   installs its Jarvis phrases on the cursor service).
//! * `ORKESTR_COMPUTER_BACKEND=mock|unsupported` swaps the OS backends
//!   (tests and CI never drive the real desktop).
//! * *Stop All AI* stops running pipelines, pending confirmations, timers and
//!   the cursor session ([`orkestr_core::Module::on_emergency_stop`]).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cursor_models;
pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_computer::cursor::CursorService;
use orkestr_computer::ComputerService;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_protocol::policy::ModuleMethod;

/// Catalogue id.
pub const ID: &str = "computer";

/// Environment switch of the OS backends (`mock`, `unsupported`).
pub const BACKEND_ENV: &str = "ORKESTR_COMPUTER_BACKEND";

/// The `computer` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct ComputerModule;

impl ComputerModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

fn backend_choice() -> String {
    std::env::var(BACKEND_ENV).unwrap_or_default()
}

/// Stops the cursor session and every assistant run; returns the runs stopped.
async fn stop_all(services: &Services, reason: &str) -> usize {
    if let Some(cursor) = services.module_service::<CursorService>() {
        let _ = cursor.stop(reason).await;
    }
    match services.module_service::<ComputerService>() {
        Some(computer) => computer.stop().await.runs_stopped as usize,
        None => 0,
    }
}

#[async_trait]
impl Module for ComputerModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::computer::register(router);
        rpc::cursor::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        let data_dir = ctx.paths().data_dir.join("computer");
        let backend: Arc<dyn orkestr_computer::ComputerBackend> = match backend_choice().as_str() {
            "mock" => Arc::new(orkestr_computer::MockBackend::default()),
            "unsupported" => Arc::new(orkestr_computer::UnsupportedBackend),
            _ => orkestr_computer::default_backend(),
        };
        let computer = ComputerService::new(orkestr_computer::ComputerDeps {
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            data_dir: data_dir.clone(),
            backend,
        });
        // Cursor capture mode (ADR-0050): same switch — `mock` never touches the real desktop.
        let screen: Arc<dyn orkestr_computer::cursor::screen::CursorBackend> = match backend_choice().as_str() {
            "mock" => Arc::new(orkestr_computer::cursor::MockScreen::default()),
            "unsupported" => Arc::new(orkestr_computer::cursor::UnsupportedScreen),
            _ => orkestr_computer::cursor::default_cursor_backend(),
        };
        let factory = Arc::new(cursor_models::CoreCursorFactory::new(data_dir.join("cursor-work")));
        factory.attach(ctx.weak_services());
        let cursor = CursorService::new(orkestr_computer::cursor::CursorDeps {
            events: ctx.events().clone(),
            security: Arc::clone(ctx.security()),
            data_dir,
            computer: Arc::clone(&computer),
            screen,
            factory,
        });
        // AI planner over the provider stack + Start-menu index (background).
        computer.set_model(Arc::new(rpc::computer::PlannerModel(ctx.weak_services())));
        computer.refresh_apps();
        ctx.provide(computer);
        ctx.provide(cursor);
        Ok(1)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        stop_all(ctx.services(), "module disabled").await;
        ctx.withdraw::<CursorService>();
        ctx.withdraw::<ComputerService>();
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        stop_all(services, "emergency").await
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        stop_all(ctx.services(), "shutdown").await;
    }
}
