//! RPC handlers of the cluster module (moved from `orkestr-core`): the
//! worker side of the node protocol (`node.*`, `jobs.offer|drain`), the job UI
//! (`jobs.*`), the coordinator view (`nodes.enroll|revoke|drain|setPolicy`)
//! and model distribution (`models.distribute`, `node.blob*`,
//! `node.modelInstall`).

pub mod jobs_ctl;
pub mod jobs_ui;
pub mod models;
pub mod node_worker;
pub mod nodes;

pub use orkestr_core::rpc::{tasks, Principal, RpcContext, RpcRouter};

/// Registers every handler of the module.
pub fn register(router: &mut RpcRouter) {
    router
        .register(node_worker::register)
        .register(nodes::register)
        .register(jobs_ui::register)
        .register(jobs_ctl::register)
        .register(models::register);
}
