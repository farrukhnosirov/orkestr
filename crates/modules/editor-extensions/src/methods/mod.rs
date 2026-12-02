//! Method markers and access policies of the `editorExtensions` module
//! (moved out of `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result
//! types live in `orkestr_extensions::api::{extensions, lsp}` (Orkestr 2.1;
//! the event payloads stay in the protocol) and are exported to
//! `packages/protocol/src/generated` by ts-rs.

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
