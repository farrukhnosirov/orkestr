//! # orkestr-mod-editor-extensions
//!
//! Built-in module `editorExtensions` (catalogue areas `extensions`, `lsp`;
//! Orkestr 2.0 stage 3): VS Code extensions for the native editor from Open
//! VSX and the language servers they bring (ADR-0025), local-only, on top of
//! the core module API ([`orkestr_core::Module`]).
//!
//! * The [`ExtensionService`] and the [`LspManager`] exist only while the
//!   module runs: [`EditorExtensionsModule`] opens them in `start` (with the
//!   LSP event forwarder and the idle reaper) and shuts the language servers
//!   down in `stop`.
//! * Other modules find the extension service by type: the Claude Code
//!   module reads the enabled extensions' folders (the native Claude Code
//!   extension's binary) — while this module is off it sees none.
//! * Deleting a project stops its language servers
//!   ([`orkestr_core::Module::on_project_deleted`]).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_domain::ProjectId;
pub use orkestr_extensions::lsp::LspManager;
pub use orkestr_extensions::ExtensionService;
use orkestr_protocol::policy::ModuleMethod;
use orkestr_storage::Migration;

/// Catalogue id.
pub const ID: &str = "editorExtensions";

/// How long stopping waits for the language servers to exit.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// The `editorExtensions` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct EditorExtensionsModule;

impl EditorExtensionsModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for EditorExtensionsModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::extensions::register(router);
        rpc::lsp::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    fn migrations(&self) -> Vec<Migration> {
        // installed extensions + language-server trust (ADR-0025)
        orkestr_extensions::extensions_migrations()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        // Open VSX registry, `<data_dir>/extensions`.
        let registry = orkestr_extensions::OpenVsxClient::new(None).map_err(|e| e.to_string())?;
        let extensions = orkestr_extensions::ExtensionService::open(
            ctx.db().clone(),
            ctx.paths().data_dir.join("extensions"),
            registry,
            Arc::new(rpc::extensions::BusExtensionEvents::new(ctx.events().clone())),
        )
        .await
        .map_err(|e| format!("extensions: {e}"))?;
        let (lsp_tx, lsp_rx) = tokio::sync::mpsc::channel(4096);
        let lsp = LspManager::new(
            lsp_tx,
            orkestr_extensions::lsp::LspConfig::default(),
            Arc::new(orkestr_platform::NativeProcessControl),
        );
        // events → bus (ends when the manager is dropped), idle reaper (ends with the module)
        rpc::lsp::spawn_forwarder(lsp_rx, ctx.events().clone());
        rpc::lsp::spawn_reaper(lsp.clone(), ctx.token().clone());
        ctx.provide(Arc::new(extensions));
        ctx.provide(Arc::new(lsp));
        Ok(2)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        if let Some(lsp) = ctx.withdraw::<LspManager>() {
            lsp.shutdown(STOP_WAIT).await;
        }
        ctx.withdraw::<ExtensionService>();
        ModuleStop::Clean
    }

    async fn on_project_deleted(&self, services: &Services, project: ProjectId) {
        if let Some(lsp) = services.module_service::<LspManager>() {
            lsp.stop_project(project);
        }
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(lsp) = ctx.service::<LspManager>() {
            lsp.shutdown(STOP_WAIT).await;
        }
    }
}
