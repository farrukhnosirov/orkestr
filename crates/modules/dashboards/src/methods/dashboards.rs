//! `dashboards.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::dashboards` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::dashboards::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Dashboards.
    List, "dashboards.list", ListDashboardsParams, ListDashboardsResult);
rpc_method!(/// One dashboard.
    Get, "dashboards.get", DashboardIdParams, DashboardResult);
rpc_method!(/// Creates or updates a dashboard.
    Save, "dashboards.save", SaveDashboardParams, DashboardResult);
rpc_method!(/// Deletes a dashboard.
    Delete, "dashboards.delete", DashboardIdParams, Empty);

/// Every `dashboards.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<List>(verb_default("dashboards.list")),
        ModuleMethod::of::<Get>(verb_default("dashboards.get")),
        ModuleMethod::of::<Save>(verb_default("dashboards.save")),
        ModuleMethod::of::<Delete>(verb_default("dashboards.delete")),
    ]
}
