//! `modules.*` (Orkestr 2.0): built-in and external modules.
//!
//! `modules.setEnabled` resolves dependencies ([`ModuleRegistry::plan`]),
//! persists the selection, starts / stops the affected modules on the fly
//! ([`crate::modules::lifecycle::apply`]), audits the change and publishes
//! `ModulesChanged` (global topic). An id with a dot is an external module:
//! enabling starts its backend (its `requires` on built-in modules must be
//! enabled), disabling stops it. Enabling built-in modules starts the
//! enabled external modules that were waiting for them.
//!
//! External modules (stage 4, [`crate::external_modules`]): `inspect` /
//! `install` / `uninstall` / `installed` / `start` / `stop` / `logs`, the UI
//! channel `invoke` (→ `ModuleInvoke` → `modules.respond`) and `call` (a core
//! call of a module UI, checked against the module's permissions) are
//! local-only; `respond` / `log` / `emit` / `status` / `statusItem` serve
//! module connections.
//!
//! [`ModuleRegistry::plan`]: crate::modules::ModuleRegistry::plan

use std::sync::Arc;

use base64::Engine as _;
use orkestr_module_host::{ExternalModuleStatus, ModuleHostService};
use orkestr_protocol::event::EventKind;
use orkestr_protocol::methods::modules::{
    self as m, CallModuleParams, EmitModuleEventParams, ExternalModulePreview, ExternalModuleResult,
    InstallModuleParams, InstalledModulesResult, InvokeModuleParams, ListModulesResult, ModuleCallResult,
    ModuleEmittedPayload, ModuleIdParams, ModuleLogLine, ModuleLogParams, ModuleLogsParams, ModuleLogsResult,
    ModulePackageParams, ModuleSelfStatus, ModuleState, ModuleStatusItemParams, ModuleStatusItemPayload, ModuleText,
    ModulesChangedPayload, RespondModuleParams, SetModuleEnabledParams, SetModuleEnabledResult,
};
use orkestr_protocol::methods::Empty;
use orkestr_protocol::{NewEvent, RpcError};
use orkestr_security::NewAudit;

use super::{Principal, RpcContext, RpcRouter};
use crate::external_modules::{self as ext, module_err};

/// Largest `.orkm` file read by `modules.inspect` / `modules.install`.
pub const MAX_PACKAGE_BYTES: u64 = 64 * 1024 * 1024;

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::List, _, _>(|ctx: RpcContext, _: Empty| async move {
            Ok::<_, RpcError>(ListModulesResult { modules: ext::all_modules(&ctx.services).await })
        })
        .method::<m::SetEnabled, _, _>(|ctx: RpcContext, p: SetModuleEnabledParams| async move {
            set_enabled(&ctx, p).await
        })
        .method::<m::Inspect, _, _>(|ctx: RpcContext, p: ModulePackageParams| async move {
            require_local(&ctx, "modules.inspect")?;
            let bytes = package_bytes(p.path.as_deref(), p.package_base64.as_deref()).await?;
            let pv = ctx.services.external_modules.host().inspect(bytes).await.map_err(module_err)?;
            Ok(ExternalModulePreview {
                manifest: to_json(&pv.manifest)?,
                sha256: pv.sha256,
                trusted: pv.trusted,
                signer_key_id: pv.signer_key_id,
                signer_fingerprint: pv.signer_fingerprint,
                installed_version: pv.installed_version,
            })
        })
        .method::<m::Install, _, _>(|ctx: RpcContext, p: InstallModuleParams| async move {
            require_local(&ctx, "modules.install")?;
            let bytes = package_bytes(p.path.as_deref(), p.package_base64.as_deref()).await?;
            let status = ctx
                .services
                .external_modules
                .install(&ctx.services, bytes, &p.accepted_sha256)
                .await
                .map_err(module_err)?;
            audit(
                &ctx,
                "modules.install",
                &status.module.manifest.id,
                serde_json::json!({
                    "version": status.module.manifest.version,
                    "sha256": status.module.sha256,
                    "trusted": status.module.trusted,
                    "signerKeyId": status.module.signer_key_id,
                }),
            )
            .await;
            external_result(&ctx, &status).await
        })
        .method::<m::Uninstall, _, _>(|ctx: RpcContext, p: ModuleIdParams| async move {
            require_local(&ctx, "modules.uninstall")?;
            ctx.services.external_modules.host().uninstall(&p.id).await.map_err(module_err)?;
            audit(&ctx, "modules.uninstall", &p.id, serde_json::json!({})).await;
            Ok(ListModulesResult { modules: ext::all_modules(&ctx.services).await })
        })
        .method::<m::Installed, _, _>(|ctx: RpcContext, _: Empty| async move {
            require_local(&ctx, "modules.installed")?;
            let list = ctx.services.external_modules.host().list().await.map_err(module_err)?;
            let modules = list.iter().map(to_json).collect::<Result<Vec<_>, _>>()?;
            Ok(InstalledModulesResult { modules })
        })
        .method::<m::Start, _, _>(|ctx: RpcContext, p: ModuleIdParams| async move {
            require_local(&ctx, "modules.start")?;
            let current = ctx.services.external_modules.host().get(&p.id).await.map_err(module_err)?;
            check_requirements(&ctx, &current)?;
            let status = ctx.services.external_modules.host().start(&p.id).await.map_err(module_err)?;
            audit(&ctx, "modules.start", &p.id, serde_json::json!({})).await;
            external_result(&ctx, &status).await
        })
        .method::<m::Stop, _, _>(|ctx: RpcContext, p: ModuleIdParams| async move {
            require_local(&ctx, "modules.stop")?;
            let status = ctx.services.external_modules.host().stop(&p.id).await.map_err(module_err)?;
            audit(&ctx, "modules.stop", &p.id, serde_json::json!({})).await;
            external_result(&ctx, &status).await
        })
        .method::<m::Logs, _, _>(|ctx: RpcContext, p: ModuleLogsParams| async move {
            require_local(&ctx, "modules.logs")?;
            let host = ctx.services.external_modules.host();
            host.get(&p.id).await.map_err(module_err)?;
            let all = host.logs(&p.id);
            let limit =
                p.limit.map_or(orkestr_module_host::host::MAX_LOG_LINES, |l| usize::try_from(l).unwrap_or(usize::MAX));
            let skip = all.len().saturating_sub(limit);
            let lines = all
                .into_iter()
                .skip(skip)
                .map(|(stream, line)| ModuleLogLine {
                    stream: match stream {
                        orkestr_module_host::supervisor::LogStream::Stdout => "stdout".to_owned(),
                        orkestr_module_host::supervisor::LogStream::Stderr => "stderr".to_owned(),
                    },
                    line,
                })
                .collect();
            Ok(ModuleLogsResult { lines })
        })
        .method::<m::Invoke, _, _>(|ctx: RpcContext, p: InvokeModuleParams| async move {
            require_local(&ctx, "modules.invoke")?;
            let result = ctx.services.external_modules.invoke(&ctx.services, p, ctx.correlation_id).await?;
            Ok(ModuleCallResult { result })
        })
        .method::<m::Call, _, _>(|ctx: RpcContext, p: CallModuleParams| async move {
            require_local(&ctx, "modules.call")?;
            call(&ctx, p).await
        })
        .method::<m::Respond, _, _>(|ctx: RpcContext, p: RespondModuleParams| async move {
            let mp = ext::require_module(&ctx, "modules.respond")?;
            ctx.services.external_modules.respond(&mp.module_id, p)?;
            Ok(Empty {})
        })
        .method::<m::Log, _, _>(|ctx: RpcContext, p: ModuleLogParams| async move {
            let mp = ext::require_module(&ctx, "modules.log")?;
            ext::log_line(&ctx.services, &mp.module_id, &p);
            Ok::<_, RpcError>(Empty {})
        })
        .method::<m::Emit, _, _>(|ctx: RpcContext, p: EmitModuleEventParams| async move {
            let mp = ext::require_module(&ctx, "modules.emit")?;
            emit(&ctx, &mp.module_id, p).await
        })
        .method::<m::Status, _, _>(|ctx: RpcContext, _: Empty| async move {
            let mp = ext::require_module(&ctx, "modules.status")?;
            let status = ctx.services.external_modules.host().get(&mp.module_id).await.map_err(module_err)?;
            let info = ext::info_of(&status, Vec::new());
            Ok(ModuleSelfStatus { module_id: info.id, version: info.version, enabled: info.enabled, state: info.state })
        })
        .method::<m::StatusItem, _, _>(|ctx: RpcContext, p: ModuleStatusItemParams| async move {
            let mp = ext::require_module(&ctx, "modules.statusItem")?;
            status_item(&ctx, &mp.module_id, p).await
        });
}

/// Longest status bar text (characters, per language).
const MAX_STATUS_TEXT: usize = 120;
/// Longest status bar tooltip (characters, per language).
const MAX_STATUS_TOOLTIP: usize = 500;

fn check_text(what: &str, text: &ModuleText, max: usize) -> Result<(), RpcError> {
    let texts: Vec<&String> = match text {
        ModuleText::Plain(s) => vec![s],
        ModuleText::Localized(map) => {
            if map.is_empty() || map.len() > 16 || map.keys().any(|k| k.is_empty() || k.len() > 16) {
                return Err(RpcError::bad_request(format!("{what}: 1-16 languages with short codes")));
            }
            map.values().collect()
        }
    };
    if texts.iter().any(|t| t.chars().count() > max || t.chars().any(char::is_control)) {
        return Err(RpcError::bad_request(format!("{what}: at most {max} characters, no control characters")));
    }
    Ok(())
}

/// `modules.statusItem`: one declared status bar item of the calling module.
async fn status_item(ctx: &RpcContext, module_id: &str, p: ModuleStatusItemParams) -> Result<Empty, RpcError> {
    let status = ctx.services.external_modules.host().get(module_id).await.map_err(module_err)?;
    if !status.module.manifest.contributes.status_bar.iter().any(|s| s.id == p.id) {
        return Err(RpcError::not_found(format!("module `{module_id}` declares no status bar item `{}`", p.id)));
    }
    if let Some(text) = &p.text {
        check_text("text", text, MAX_STATUS_TEXT)?;
    }
    if let Some(tooltip) = &p.tooltip {
        check_text("tooltip", tooltip, MAX_STATUS_TOOLTIP)?;
    }
    if p.text.is_none() && p.tooltip.is_none() {
        return Ok(Empty {});
    }
    let ev = NewEvent::new(EventKind::ModuleStatusItem(ModuleStatusItemPayload {
        module_id: module_id.to_owned(),
        id: p.id,
        text: p.text,
        tooltip: p.tooltip,
    }))
    .correlation(ctx.correlation_id);
    ctx.services.events.publish(ev).await.map_err(|e| RpcError::internal(format!("could not publish: {e}")))?;
    Ok(Empty {})
}

fn require_local(ctx: &RpcContext, method: &str) -> Result<(), RpcError> {
    if ctx.principal.is_local() {
        Ok(())
    } else {
        Err(RpcError::forbidden(format!("{method} is local-only")).with_data(serde_json::json!({ "localOnly": true })))
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> Result<serde_json::Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::internal(format!("serialize: {e}")))
}

/// The package bytes of `path` or `packageBase64` (exactly one).
async fn package_bytes(path: Option<&str>, base64: Option<&str>) -> Result<Vec<u8>, RpcError> {
    match (path, base64) {
        (Some(path), None) => {
            let meta = tokio::fs::metadata(path).await.map_err(|e| RpcError::bad_request(format!("{path}: {e}")))?;
            if !meta.is_file() {
                return Err(RpcError::bad_request(format!("{path} is not a file")));
            }
            if meta.len() > MAX_PACKAGE_BYTES {
                return Err(RpcError::bad_request(format!("{path} is larger than {MAX_PACKAGE_BYTES} bytes")));
            }
            tokio::fs::read(path).await.map_err(|e| RpcError::bad_request(format!("{path}: {e}")))
        }
        (None, Some(b64)) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|_| RpcError::bad_request("packageBase64 is not base64"))?;
            if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_PACKAGE_BYTES {
                return Err(RpcError::bad_request(format!("the package is larger than {MAX_PACKAGE_BYTES} bytes")));
            }
            Ok(bytes)
        }
        _ => Err(RpcError::bad_request("pass exactly one of `path` and `packageBase64`")),
    }
}

async fn external_result(ctx: &RpcContext, status: &ExternalModuleStatus) -> Result<ExternalModuleResult, RpcError> {
    let all = ext::all_modules(&ctx.services).await;
    let module =
        all.into_iter().find(|i| i.id == status.module.manifest.id).unwrap_or_else(|| ext::info_of(status, Vec::new()));
    Ok(ExternalModuleResult { module, status: to_json(status)? })
}

async fn audit(ctx: &RpcContext, action: &str, id: &str, details: serde_json::Value) {
    ctx.services
        .security
        .audit
        .record(
            NewAudit::new(ctx.actor(), action, format!("module:{id}"), orkestr_domain::AuditOutcome::Executed)
                .details(details),
        )
        .await;
}

/// Built-in requirements of an external module must be enabled.
fn check_requirements(ctx: &RpcContext, status: &ExternalModuleStatus) -> Result<(), RpcError> {
    let missing = ext::missing_builtin_requirements(&ctx.services, status)?;
    if missing.is_empty() {
        return Ok(());
    }
    let id = &status.module.manifest.id;
    Err(RpcError::conflict(format!(
        "module `{id}` requires the built-in module(s) {} — enable them first",
        missing.join(", ")
    ))
    .with_data(serde_json::json!({ "module": id, "requires": missing })))
}

async fn set_enabled(ctx: &RpcContext, p: SetModuleEnabledParams) -> Result<SetModuleEnabledResult, RpcError> {
    if !ctx.principal.is_local() {
        return Err(
            RpcError::forbidden("modules.setEnabled is local-only").with_data(serde_json::json!({ "localOnly": true }))
        );
    }
    if p.id.contains('.') {
        return set_external_enabled(ctx, p).await;
    }
    let services = &ctx.services;
    let registry = &services.modules;
    let _op = registry.op.lock().await;
    let changes = registry.plan(&p.id, p.enabled, p.cascade)?;
    // External modules that need a built-in module being turned off.
    let disabled: Vec<&str> = changes.iter().filter(|c| !c.enabled).map(|c| c.id).collect();
    let dependents = if disabled.is_empty() { Vec::new() } else { ext::enabled_dependents(services, &disabled).await };
    if !dependents.is_empty() && !p.cascade {
        return Err(RpcError::conflict(format!(
            "module `{}` is required by enabled modules: {}",
            p.id,
            dependents.join(", ")
        ))
        .with_data(serde_json::json!({ "module": p.id, "requiredBy": dependents })));
    }
    for d in &dependents {
        services.external_modules.host().disable(d).await.map_err(module_err)?;
    }
    registry.commit_starting(&changes)?;
    crate::modules::lifecycle::apply(services, &changes).await;
    // External modules waiting for a module enabled now start.
    let enabled: Vec<&str> = changes.iter().filter(|c| c.enabled).map(|c| c.id).collect();
    let started = ext::start_waiting(services, &enabled).await;
    let modules = ext::all_modules(services).await;
    let restart_required = modules.iter().any(|m| m.state == ModuleState::RestartRequired);
    if !changes.is_empty() || !dependents.is_empty() {
        let applied: Vec<serde_json::Value> = changes
            .iter()
            .map(|c| serde_json::json!({ "module": c.id, "enabled": c.enabled }))
            .chain(dependents.iter().map(|d| serde_json::json!({ "module": d, "enabled": false })))
            .chain(started.iter().map(|d| serde_json::json!({ "module": d, "started": true })))
            .collect();
        audit(
            ctx,
            "modules.setEnabled",
            &p.id,
            serde_json::json!({
                "enabled": p.enabled,
                "cascade": p.cascade,
                "changes": applied,
                "restartRequired": restart_required,
            }),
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

/// `modules.setEnabled` of an external module (the host emits `ModulesChanged`).
async fn set_external_enabled(ctx: &RpcContext, p: SetModuleEnabledParams) -> Result<SetModuleEnabledResult, RpcError> {
    let services = &ctx.services;
    let host = services.external_modules.host();
    let status = host.get(&p.id).await.map_err(module_err)?;
    let mut changes = Vec::new();
    if p.enabled {
        check_requirements(ctx, &status)?;
        host.enable(&p.id).await.map_err(module_err)?;
        changes.push(serde_json::json!({ "module": p.id, "enabled": true }));
    } else {
        let dependents = ext::enabled_dependents(services, &[p.id.as_str()]).await;
        if !dependents.is_empty() && !p.cascade {
            return Err(RpcError::conflict(format!(
                "module `{}` is required by enabled modules: {}",
                p.id,
                dependents.join(", ")
            ))
            .with_data(serde_json::json!({ "module": p.id, "requiredBy": dependents })));
        }
        for d in &dependents {
            host.disable(d).await.map_err(module_err)?;
            changes.push(serde_json::json!({ "module": d, "enabled": false }));
        }
        host.disable(&p.id).await.map_err(module_err)?;
        changes.push(serde_json::json!({ "module": p.id, "enabled": false }));
    }
    audit(
        ctx,
        "modules.setEnabled",
        &p.id,
        serde_json::json!({ "enabled": p.enabled, "cascade": p.cascade, "changes": changes, "external": true }),
    )
    .await;
    let modules = ext::all_modules(services).await;
    let restart_required = modules.iter().any(|m| m.state == ModuleState::RestartRequired);
    Ok(SetModuleEnabledResult { modules, restart_required })
}

/// `modules.call`: the app calls `method` for the UI of `moduleId`; the
/// dispatch runs as that module (its permissions, audited).
async fn call(ctx: &RpcContext, p: CallModuleParams) -> Result<ModuleCallResult, RpcError> {
    let status = ctx.services.external_modules.host().get(&p.module_id).await.map_err(module_err)?;
    if !status.module.enabled {
        return Err(RpcError::module_disabled(&p.module_id, &p.method));
    }
    let router = ctx.services.external_modules.router()?;
    let inner = RpcContext {
        services: Arc::clone(&ctx.services),
        session_id: ctx.session_id,
        correlation_id: ctx.correlation_id,
        principal: Principal::Module(ext::ui_principal(&status)),
    };
    let result = Box::pin(router.dispatch(inner, &p.method, p.params)).await?;
    Ok(ModuleCallResult { result })
}

async fn emit(ctx: &RpcContext, module_id: &str, p: EmitModuleEventParams) -> Result<Empty, RpcError> {
    let name_ok = (1..=64).contains(&p.name.len())
        && p.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'));
    if !name_ok {
        return Err(RpcError::bad_request("event name must be 1-64 chars of [A-Za-z0-9_.:-]"));
    }
    let size = serde_json::to_vec(&p.payload).map(|v| v.len()).unwrap_or(usize::MAX);
    if size > ext::MAX_EMIT_BYTES {
        return Err(RpcError::bad_request(format!("the payload is larger than {} bytes", ext::MAX_EMIT_BYTES)));
    }
    let ev = NewEvent::new(EventKind::ModuleEmitted(ModuleEmittedPayload {
        module_id: module_id.to_owned(),
        name: p.name,
        payload: p.payload,
    }))
    .correlation(ctx.correlation_id);
    ctx.services.events.publish(ev).await.map_err(|e| RpcError::internal(format!("could not publish: {e}")))?;
    Ok(Empty {})
}
