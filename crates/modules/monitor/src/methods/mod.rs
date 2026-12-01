//! Method markers and access policies of the module (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3).

pub mod monitor;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module.
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    monitor::methods()
}
