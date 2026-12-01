//! `widgets.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::widgets` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::widgets::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Plugin widgets.
    List, "widgets.list", Empty, ListWidgetsResult);
rpc_method!(/// Sandboxed HTML bundle of a plugin widget.
    Bundle, "widgets.bundle", WidgetBundleParams, WidgetBundleResult);

/// Every `widgets.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![ModuleMethod::of::<List>(verb_default("widgets.list")), ModuleMethod::of::<Bundle>(MethodPolicy::read())]
}
