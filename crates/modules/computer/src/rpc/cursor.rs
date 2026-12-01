//! Cursor capture mode (`computer.cursor*`, ADR-0050). Thin adapters over
//! [`orkestr_computer::cursor::CursorService`]; the `computer` area policy
//! keeps them local-only (Admin + step-up like the rest of the area).

use std::sync::Arc;

use orkestr_computer::cursor::CursorService;
use orkestr_core::module_api::require_service;
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_protocol::methods::Empty;
use orkestr_protocol::RpcError;

use crate::methods::cursor as m;

fn cursor(ctx: &RpcContext) -> Result<Arc<CursorService>, RpcError> {
    require_service::<CursorService>(&ctx.services, crate::ID)
}

/// Registers the methods.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::CursorStatusMethod, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(cursor(&ctx)?.status().await)
        })
        .method::<m::CursorStart, _, _>(|ctx: RpcContext, p: m::CursorStartParams| async move {
            Ok(cursor(&ctx)?.start(&p.task, &p.lang, &p.source).await?)
        })
        .method::<m::CursorStop, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(cursor(&ctx)?.stop("stop").await)
        })
        .method::<m::CursorPause, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(cursor(&ctx)?.pause().await)
        })
        .method::<m::CursorResume, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(cursor(&ctx)?.resume().await)
        })
        .method::<m::CursorAnswer, _, _>(|ctx: RpcContext, p: m::CursorAnswerParams| async move {
            Ok(cursor(&ctx)?.answer(&p.text).await?)
        })
        .method::<m::CursorConfirm, _, _>(|ctx: RpcContext, p: m::CursorConfirmParams| async move {
            Ok(cursor(&ctx)?.confirm(p.approve, p.confirmation_id.as_deref()).await?)
        })
        .method::<m::CursorConsent, _, _>(|ctx: RpcContext, p: m::CursorConsentParams| async move {
            Ok(cursor(&ctx)?.consent(&p.backend, p.granted).await?)
        })
        .method::<m::CursorSetSettings, _, _>(|ctx: RpcContext, p: m::CursorSetSettingsParams| async move {
            Ok(cursor(&ctx)?.set_settings(p.settings).await?)
        })
        .method::<m::CursorScreenshot, _, _>(|ctx: RpcContext, p: m::CursorShotParams| async move {
            Ok(cursor(&ctx)?.screenshot(&p.id)?)
        });
}
