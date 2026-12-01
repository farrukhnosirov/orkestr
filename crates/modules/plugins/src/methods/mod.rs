//! Method markers and access policies of the module (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3).

pub mod plugins;
pub mod widgets;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module.
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let mut all = plugins::methods();
    all.extend(widgets::methods());
    all
}
