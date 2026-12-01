//! Method markers and access policies of the computer module (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types live in
//! `orkestr_computer::api` and are exported to
//! `packages/protocol/src/generated` by ts-rs under unchanged file names.

pub mod computer;
pub mod cursor;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module (`computer.*` incl. `computer.cursor*`).
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let mut all = computer::methods();
    all.extend(cursor::methods());
    all
}
