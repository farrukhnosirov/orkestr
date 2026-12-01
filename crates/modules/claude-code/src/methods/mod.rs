//! Method markers and access policies of the `claudeCode` module (moved out
//! of `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::{claude_code, claude_engine}` (the session
//! supervisor in `orkestr-providers` and the events use them).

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
