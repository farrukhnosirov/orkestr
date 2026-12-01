//! Environments + deployments (`environments.*`, `deploy.*`, ADR-0041). **Owner: WP4.**
//!
//! Thin handlers over [`orkestr_deploy::DeployService`] (created by the
//! module's `start`, found with [`require_service`]): they resolve the
//! project (root path, remote project scope) and the calling actor. Deploys to
//! protected environments come back `AwaitingApproval` with the approval id
//! and run after the approval is granted.

use std::path::PathBuf;
use std::sync::Arc;

use orkestr_core::error::storage_to_rpc;
use orkestr_core::module_api::require_service;
use orkestr_core::rpc::{Principal, RpcContext, RpcRouter};
use orkestr_deploy::DeployService;
use orkestr_domain::{Actor, EnvironmentId, Project, ProjectId};
use orkestr_protocol::methods::Empty;
use orkestr_protocol::RpcError;

use crate::methods::deploy as m;

fn svc(ctx: &RpcContext) -> Result<Arc<DeployService>, RpcError> {
    require_service::<DeployService>(&ctx.services, crate::ID)
}

async fn load_project(ctx: &RpcContext, id: ProjectId) -> Result<Project, RpcError> {
    ctx.services
        .projects
        .get(id)
        .await
        .map_err(storage_to_rpc)?
        .ok_or_else(|| RpcError::not_found(format!("project {id} not found")))
}

fn actor(ctx: &RpcContext) -> Actor {
    match &ctx.principal {
        Principal::Local => ctx.services.security.user(),
        Principal::Remote(rp) => Actor::RemoteDevice(rp.device_id),
        Principal::Module(_) => Actor::System,
    }
}

/// Remote callers restricted to some projects may only touch those.
fn check_scope(ctx: &RpcContext, project: ProjectId) -> Result<(), RpcError> {
    if let Principal::Remote(rp) = &ctx.principal {
        if !rp.project_ids.is_empty() && !rp.project_ids.contains(&project) {
            return Err(RpcError::forbidden("this device has no access to the project"));
        }
    }
    Ok(())
}

async fn project_root(ctx: &RpcContext, project: ProjectId) -> Result<PathBuf, RpcError> {
    check_scope(ctx, project)?;
    let p = load_project(ctx, project).await?;
    p.root_path
        .map(PathBuf::from)
        .ok_or_else(|| RpcError::bad_request("the project has no local folder to deploy from"))
}

async fn env_project(ctx: &RpcContext, env: EnvironmentId) -> Result<ProjectId, RpcError> {
    let rec = svc(ctx)?.environment(env).await?;
    check_scope(ctx, rec.environment.project_id)?;
    Ok(rec.environment.project_id)
}

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::EnvironmentsList, _, _>(|ctx: RpcContext, p: m::ListEnvironmentsParams| async move {
            check_scope(&ctx, p.project_id)?;
            load_project(&ctx, p.project_id).await?;
            Ok(m::ListEnvironmentsResult { environments: svc(&ctx)?.list_environments(p.project_id).await? })
        })
        .method::<m::EnvironmentsCreate, _, _>(|ctx: RpcContext, p: m::CreateEnvironmentParams| async move {
            check_scope(&ctx, p.project_id)?;
            load_project(&ctx, p.project_id).await?;
            let by = actor(&ctx);
            Ok(m::EnvironmentResult { environment: svc(&ctx)?.create_environment(p, by).await? })
        })
        .method::<m::EnvironmentsUpdate, _, _>(|ctx: RpcContext, p: m::UpdateEnvironmentParams| async move {
            env_project(&ctx, p.environment_id).await?;
            let by = actor(&ctx);
            Ok(m::EnvironmentResult { environment: svc(&ctx)?.update_environment(p, by).await? })
        })
        .method::<m::EnvironmentsDelete, _, _>(|ctx: RpcContext, p: m::EnvironmentIdParams| async move {
            env_project(&ctx, p.environment_id).await?;
            svc(&ctx)?.delete_environment(p.environment_id, actor(&ctx)).await?;
            Ok(Empty {})
        })
        .method::<m::Adapters, _, _>(|ctx: RpcContext, _p: Empty| async move {
            Ok(m::AdaptersResult { adapters: svc(&ctx)?.adapter_infos().await? })
        })
        .method::<m::Plan, _, _>(|ctx: RpcContext, p: m::DeployParams| async move {
            let root = project_root(&ctx, env_project(&ctx, p.environment_id).await?).await?;
            Ok(m::DeployPlanResult { plan: svc(&ctx)?.plan(&p, &root).await? })
        })
        .method::<m::Start, _, _>(|ctx: RpcContext, p: m::DeployParams| async move {
            let root = project_root(&ctx, env_project(&ctx, p.environment_id).await?).await?;
            Ok(svc(&ctx)?.start(&p, &root, actor(&ctx)).await?)
        })
        .method::<m::Cancel, _, _>(|ctx: RpcContext, p: m::DeploymentIdParams| async move {
            let d = svc(&ctx)?.get(p.deployment_id).await?;
            check_scope(&ctx, d.deployment.project_id)?;
            Ok(svc(&ctx)?.cancel(p.deployment_id, actor(&ctx)).await?)
        })
        .method::<m::List, _, _>(|ctx: RpcContext, p: m::ListDeploymentsParams| async move {
            check_scope(&ctx, p.project_id)?;
            Ok(m::ListDeploymentsResult {
                deployments: svc(&ctx)?.list(p.project_id, p.environment_id, p.limit).await?,
            })
        })
        .method::<m::Get, _, _>(|ctx: RpcContext, p: m::DeploymentIdParams| async move {
            let d = svc(&ctx)?.get(p.deployment_id).await?;
            check_scope(&ctx, d.deployment.project_id)?;
            Ok(d)
        })
        .method::<m::Logs, _, _>(|ctx: RpcContext, p: m::DeployLogsParams| async move {
            let d = svc(&ctx)?.get(p.deployment_id).await?;
            check_scope(&ctx, d.deployment.project_id)?;
            Ok(svc(&ctx)?.logs(p.deployment_id, p.offset.unwrap_or(0)).await?)
        })
        .method::<m::Rollback, _, _>(|ctx: RpcContext, p: m::RollbackDeploymentParams| async move {
            let root = project_root(&ctx, env_project(&ctx, p.environment_id).await?).await?;
            Ok(svc(&ctx)?.rollback(&p, &root, actor(&ctx)).await?)
        });
}
