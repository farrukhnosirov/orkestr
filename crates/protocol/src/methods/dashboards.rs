//! `dashboards.*` — Dashboard Builder: per-project and global dashboards on a
//! 12-column grid with built-in and plugin widgets (Phase 7, ADR-0034).
//! **Owner: WP3** (store `crates/modules/dashboards/src/store.rs`, handlers `crates/modules/dashboards/src/rpc/dashboards.rs`).
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_mod_dashboards::api`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use orkestr_domain::{DashboardId, ProjectId};

/// Grid columns of every dashboard.
pub const DASHBOARD_COLUMNS: u32 = 12;
/// Max widgets on one dashboard.
pub const MAX_DASHBOARD_WIDGETS: usize = 64;
/// Max serialized size of one widget instance config (bytes).
pub const MAX_WIDGET_CONFIG_BYTES: usize = 16 * 1024;

/// `DashboardChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardChangedPayload {
    /// Dashboard.
    pub dashboard_id: DashboardId,
    /// Project (`None` = global).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_id: Option<ProjectId>,
    /// Deleted (otherwise created/updated).
    pub deleted: bool,
    /// Version after the change.
    pub version: u32,
}
