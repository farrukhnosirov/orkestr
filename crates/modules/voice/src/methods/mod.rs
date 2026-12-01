//! Method markers and access policies of the voice module (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! where the domain crates use them (`orkestr_voice::api`,
//! `orkestr_computer::api::jarvis`) and are exported to
//! `packages/protocol/src/generated` by ts-rs under unchanged file names.

pub mod jarvis;
pub mod voice;

use orkestr_protocol::policy::ModuleMethod;

/// Every method of the module (`voice.*`, then `jarvis.*`).
#[must_use]
pub fn all() -> Vec<ModuleMethod> {
    let mut all = voice::methods();
    all.extend(jarvis::methods());
    all
}
