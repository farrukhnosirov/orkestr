//! `architecture.*` method markers and policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay in
//! `orkestr_protocol::methods::architecture`: `orkestr-insight` (a core crate:
//! execution replay) and the `ArchitectureUpdated` event use them.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::architecture::*;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `architecture.map`.
    Map, "architecture.map", ArchMapParams, ArchMapResult
);
rpc_method!(
    /// `architecture.refresh`.
    Refresh, "architecture.refresh", ArchRefreshParams, ArchRefreshResult
);
rpc_method!(
    /// `architecture.diff`.
    Diff, "architecture.diff", ArchDiffParams, ArchDiffResult
);

/// Every method of the module with its policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Map>(verb_default("architecture.map")),
        // a full scan of the project: costly work
        ModuleMethod::of::<Refresh>(MethodPolicy::expensive()),
        ModuleMethod::of::<Diff>(verb_default("architecture.diff")),
    ]
}
