//! # orkestr-mod-vscode
//!
//! Built-in module `vscode` (catalogue area `vscode`; Orkestr 2.0 stage 3):
//! the embedded VS Code server of `orkestr-vscode-host` (VSCodium REH web)
//! behind `vscode.*`, local-only, on top of the core module API
//! ([`orkestr_core::Module`]).
//!
//! * The [`VsCodeHost`] exists only while the module runs: [`VsCodeModule`]
//!   creates it in `start` (nothing is downloaded or started until the user
//!   asks — `vscode.install` / `vscode.start`) with its bridge watchers and
//!   the idle auto-stop timer, and shuts it down (server + loops) in `stop`.
//! * The server runs (untrusted) extension code: *Stop All AI* stops it too
//!   ([`orkestr_core::Module::on_emergency_stop`]), and it never outlives the
//!   core ([`orkestr_core::Module::shutdown`]).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop, Services};
use orkestr_protocol::policy::ModuleMethod;
pub use orkestr_vscode_host::VsCodeHost;

/// Catalogue id.
pub const ID: &str = "vscode";

/// The `vscode` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct VsCodeModule;

impl VsCodeModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

/// `<data_dir>/vscode-server`: the root of the VS Code host (other modules
/// read its extensions folder through [`orkestr_vscode_host::install::Layout`]).
#[must_use]
pub fn root(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("vscode-server")
}

#[async_trait]
impl Module for VsCodeModule {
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
        let info = ctx.platform().info();
        let host = VsCodeHost::new(
            orkestr_vscode_host::HostOptions::new(
                root(&ctx.paths().data_dir),
                info.os,
                info.arch,
                Arc::new(orkestr_platform::NativeProcessControl),
            )
            .with_events(ctx.events().clone()),
        )
        .map_err(|e| format!("VS Code host: {e}"))?;
        // bridge status / signals watchers + the idle auto-stop timer
        host.spawn_background();
        ctx.provide(Arc::new(host));
        Ok(3)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        if let Some(host) = ctx.withdraw::<VsCodeHost>() {
            host.shutdown().await;
        }
        ModuleStop::Clean
    }

    async fn on_emergency_stop(&self, services: &Services) -> usize {
        let Some(host) = services.module_service::<VsCodeHost>() else { return 0 };
        let running = usize::from(host.status().running.is_some());
        if let Err(e) = host.stop().await {
            tracing::error!(error = %e, "Stop All AI could not stop the VS Code server");
        }
        running
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(host) = ctx.service::<VsCodeHost>() {
            host.shutdown().await;
        }
    }
}
