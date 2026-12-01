//! # orkestr-mod-voice
//!
//! Built-in module `voice` (catalogue areas `voice`, `jarvis`; Orkestr 2.0
//! stage 3): the speech engines of `orkestr-voice` behind `voice.*`
//! (ADR-0017, ADR-0046, ADR-0054) and the Jarvis persona / conversation
//! behind `jarvis.*` (ADR-0049), on top of the core module API
//! ([`orkestr_core::Module`]).
//!
//! * The [`VoiceService`] exists only while the module runs: [`VoiceModule`]
//!   creates it in `start` and drops it (stopping the resident whisper.cpp
//!   server) in `stop`.
//! * Cursor capture mode of the `computer` module speaks in the Jarvis
//!   manner: when both run, this module installs the phrase hook on the
//!   cursor service it finds by type (no crate dependency on the computer
//!   module).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod methods;
pub mod rpc;

use std::sync::Arc;

use async_trait::async_trait;
use orkestr_computer::cursor::CursorService;
use orkestr_core::rpc::RpcRouter;
use orkestr_core::{Module, ModuleCtx, ModuleStop};
use orkestr_protocol::policy::ModuleMethod;
use orkestr_voice::VoiceService;

/// Catalogue id.
pub const ID: &str = "voice";

/// The `voice` module.
#[derive(Debug, Default, Clone, Copy)]
pub struct VoiceModule;

impl VoiceModule {
    /// The module as the core links it.
    #[must_use]
    pub fn linked() -> Arc<dyn Module> {
        Arc::new(Self)
    }
}

#[async_trait]
impl Module for VoiceModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn register_rpc(&self, router: &mut RpcRouter) {
        rpc::voice::register(router);
        rpc::jarvis::register(router);
    }

    fn methods(&self) -> Vec<ModuleMethod> {
        methods::all()
    }

    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String> {
        ctx.provide(Arc::new(VoiceService::new(ctx.paths().data_dir.join("voice"))));
        if let Some(cursor) = ctx.service::<CursorService>() {
            rpc::jarvis::install_cursor_phrases(ctx.db().clone(), &cursor);
        }
        Ok(0)
    }

    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop {
        if let Some(voice) = ctx.withdraw::<VoiceService>() {
            voice.stop_whisper().await;
        }
        ModuleStop::Clean
    }

    async fn shutdown(&self, ctx: &ModuleCtx) {
        if let Some(voice) = ctx.service::<VoiceService>() {
            voice.stop_whisper().await;
        }
    }

    async fn on_module_started(&self, ctx: &ModuleCtx, other: &'static str) {
        if other == "computer" {
            if let Some(cursor) = ctx.service::<CursorService>() {
                rpc::jarvis::install_cursor_phrases(ctx.db().clone(), &cursor);
            }
        }
    }
}
