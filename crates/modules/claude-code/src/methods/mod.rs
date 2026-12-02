//! Method markers and access policies of the `claudeCode` module (moved out
//! of `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types of
//! the methods live in this crate (`crate::api`, Orkestr 2.1); the types the
//! session supervisor in `orkestr-providers`, the core and the events use stay
//! in `orkestr_protocol::methods::{claude_code, claude_engine}`.

pub mod claude_code;
pub mod claude_engine;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module (`claudeCode.*`, then `claudeEngine.*`).
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let mut all = claude_code::methods();
    all.extend(claude_engine::methods());
    all
}
