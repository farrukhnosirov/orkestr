//! `detective.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::detective` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::detective::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Opens an incident and starts the investigation.
    Open, "detective.open", OpenIncidentParams, IncidentResult);
rpc_method!(/// Incidents.
    List, "detective.list", ListIncidentsParams, ListIncidentsResult);
rpc_method!(/// One incident.
    Get, "detective.get", IncidentActionParams, IncidentResult);
rpc_method!(/// Human gate 1: approve the agent fix.
    ApproveFix, "detective.approveFix", IncidentActionParams, IncidentResult);
rpc_method!(/// Human gate 2: approve merging the fix branch.
    ApproveMerge, "detective.approveMerge", IncidentActionParams, IncidentResult);
rpc_method!(/// Cancels an incident at any stage.
    Cancel, "detective.cancel", IncidentActionParams, IncidentResult);
rpc_method!(/// Bug Detective settings.
    Settings, "detective.settings", Empty, DetectiveSettings);
rpc_method!(/// Saves Bug Detective settings (validated; local only).
    SetSettings, "detective.setSettings", DetectiveSettings, DetectiveSettings);

/// Every `detective.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Open>(MethodPolicy::expensive()),
        ModuleMethod::of::<List>(verb_default("detective.list")),
        ModuleMethod::of::<Get>(verb_default("detective.get")),
        ModuleMethod::of::<ApproveFix>(MethodPolicy::expensive()),
        ModuleMethod::of::<ApproveMerge>(MethodPolicy::dangerous()),
        ModuleMethod::of::<Cancel>(MethodPolicy::emergency()),
        ModuleMethod::of::<Settings>(MethodPolicy::read()),
        ModuleMethod::of::<SetSettings>(MethodPolicy::local()),
    ]
}
