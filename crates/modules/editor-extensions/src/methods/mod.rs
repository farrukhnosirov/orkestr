//! Method markers and access policies of the `editorExtensions` module
//! (moved out of `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result
//! types stay in `orkestr_protocol::methods::{extensions, lsp}` (events carry
//! them) and are exported to `packages/protocol/src/generated` by ts-rs.

pub mod extensions;
pub mod lsp;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module (`extensions.*`, then `lsp.*`).
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let mut all = extensions::methods();
    all.extend(lsp::methods());
    all
}
