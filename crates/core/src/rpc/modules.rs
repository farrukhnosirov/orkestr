//! `modules.list` / `modules.setEnabled` (Orkestr 2.0).
//!
//! `modules.setEnabled` resolves dependencies ([`ModuleRegistry::plan`]),
//! persists the selection, starts / stops the affected modules on the fly
//! ([`crate::modules::lifecycle::apply`]), audits the change and publishes
//! `ModulesChanged` (global topic).
//!
//! [`ModuleRegistry::plan`]: crate::modules::ModuleRegistry::plan

use orkestr_protocol::event::EventKind;
use orkestr_protocol::methods::modules::{
    self as m, ListModulesResult, ModuleState, ModulesChangedPayload, SetModuleEnabledParams, SetModuleEnabledResult,
};
use orkestr_protocol::methods::Empty;
use orkestr_protocol::{NewEvent, RpcError};
use orkestr_security::NewAudit;

use super::{RpcContext, RpcRouter};

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::List, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(ListModulesResult { modules: ctx.services.modules.list() })
        })
        .method::<m::SetEnabled, _, _>(|ctx: RpcContext, p: SetModuleEnabledParams| async move {
            set_enabled(&ctx, p).await
        });
}

async fn set_enabled(ctx: &RpcContext, p: SetModuleEnabledParams) -> Result<SetModuleEnabledResult, RpcError> {
    if !ctx.principal.is_local() {
        return Err(
            RpcError::forbidden("modules.setEnabled is local-only").with_data(serde_json::json!({ "localOnly": true }))
        );
    }
    let services = &ctx.services;
    let registry = &services.modules;
    let _op = registry.op.lock().await;
    let changes = registry.plan(&p.id, p.enabled, p.cascade)?;
    registry.commit(&changes)?;
    crate::modules::lifecycle::apply(services, &changes).await;
    let modules = registry.list();
    let restart_required = modules.iter().any(|m| m.state == ModuleState::RestartRequired);
    if !changes.is_empty() {
        let sec = &services.security;
        let applied: Vec<serde_json::Value> =
            changes.iter().map(|c| serde_json::json!({ "module": c.id, "enabled": c.enabled })).collect();
        sec.audit
            .record(
                NewAudit::new(
                    ctx.actor(),
                    "modules.setEnabled",
                    format!("module:{}", p.id),
                    orkestr_domain::AuditOutcome::Executed,
                )
                .details(serde_json::json!({
                    "enabled": p.enabled,
                    "cascade": p.cascade,
                    "changes": applied,
                    "restartRequired": restart_required,
                })),
            )
            .await;
        let ev = NewEvent::new(EventKind::ModulesChanged(ModulesChangedPayload { modules: modules.clone() }))
            .correlation(ctx.correlation_id);
        if let Err(e) = services.events.publish(ev).await {
            tracing::warn!(error = %e, "failed to publish ModulesChanged");
        }
    }
    Ok(SetModuleEnabledResult { modules, restart_required })
}
