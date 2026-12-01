//! `deploy.*` / `environments.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::deploy` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::deploy::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Environments of a project.
    EnvironmentsList, "environments.list", ListEnvironmentsParams, ListEnvironmentsResult);
rpc_method!(/// Creates an environment.
    EnvironmentsCreate, "environments.create", CreateEnvironmentParams, EnvironmentResult);
rpc_method!(/// Updates an environment (admin + step-up).
    EnvironmentsUpdate, "environments.update", UpdateEnvironmentParams, EnvironmentResult);
rpc_method!(/// Deletes an environment (admin + step-up).
    EnvironmentsDelete, "environments.delete", EnvironmentIdParams, Empty);
rpc_method!(/// Deployment adapters and their availability.
    Adapters, "deploy.adapters", Empty, AdaptersResult);
rpc_method!(/// Plans a deployment (redacted previews, no side effects).
    Plan, "deploy.plan", DeployParams, DeployPlanResult);
rpc_method!(/// Starts a deployment (protected → approval first).
    Start, "deploy.start", DeployParams, DeploymentResult);
rpc_method!(/// Cancels a running deployment (emergency class).
    Cancel, "deploy.cancel", DeploymentIdParams, DeploymentResult);
rpc_method!(/// Deployments of a project.
    List, "deploy.list", ListDeploymentsParams, ListDeploymentsResult);
rpc_method!(/// One deployment.
    Get, "deploy.get", DeploymentIdParams, DeploymentResult);
rpc_method!(/// Deployment log lines.
    Logs, "deploy.logs", DeployLogsParams, DeployLogsResult);
rpc_method!(/// Rolls an environment back to a previous version.
    Rollback, "deploy.rollback", RollbackDeploymentParams, DeploymentResult);

/// Every `deploy.*` / `environments.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<EnvironmentsList>(verb_default("environments.list")),
        ModuleMethod::of::<EnvironmentsCreate>(verb_default("environments.create")),
        ModuleMethod::of::<EnvironmentsUpdate>(MethodPolicy::admin_step_up()),
        ModuleMethod::of::<EnvironmentsDelete>(MethodPolicy::admin_step_up()),
        ModuleMethod::of::<Adapters>(MethodPolicy::read()),
        ModuleMethod::of::<Plan>(MethodPolicy::read()),
        ModuleMethod::of::<Start>(MethodPolicy::dangerous()),
        ModuleMethod::of::<Cancel>(MethodPolicy::emergency()),
        ModuleMethod::of::<List>(verb_default("deploy.list")),
        ModuleMethod::of::<Get>(verb_default("deploy.get")),
        ModuleMethod::of::<Logs>(verb_default("deploy.logs")),
        ModuleMethod::of::<Rollback>(MethodPolicy::dangerous()),
    ]
}
