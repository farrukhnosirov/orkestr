//! Orkestr external modules (Orkestr 2.0, stage 4).
//!
//! An external module is a third-party extension with an optional native
//! backend process (any language) and an optional UI shown in an isolated
//! iframe of the desktop app.
//!
//! * [`manifest`]: `orkestr-module.json` types and strict validation (id,
//!   semver, ABI 1, permissions, contribution points, backend, UI, requires).
//! * [`package`]: `.orkm` packages: the `.orkp` container, unpacking guards
//!   and signature scheme of `orkestr-trust` (one trust chain with plugins), dev mode
//!   via `ORKESTR_MODULES_DEV=1`.
//! * [`store`]: installed modules in SQLite ([`MIGRATIONS`], owner `module-host`).
//! * [`supervisor`]: backend process supervision: restart with backoff,
//!   quarantine after 3 consecutive failures, Job Object (Windows) for tree
//!   kill and memory cap.
//! * [`tokens`]: scoped module tokens and `authorize(token, method)`.
//! * [`host`]: [`ModuleHost`] behind the [`ModuleHostService`] trait, events
//!   through [`ModuleEventSink`] (no dependency on `orkestr-core`).
//!
//! TypeScript bindings of the public types are generated into
//! `packages/module-sdk/src/generated` by `cargo test -p orkestr-module-host export_bindings`.

#![forbid(unsafe_code)]

pub mod error;
pub mod host;
pub mod manifest;
pub mod package;
pub mod store;
pub mod supervisor;
pub mod tokens;

pub use error::{ModuleError, ModuleResult};
pub use host::{
    BackendState, ExternalModuleStatus, ModuleEventSink, ModuleHost, ModuleHostConfig, ModuleHostEvent,
    ModuleHostService, ModulePreview, NoopSink, StopReason,
};
pub use manifest::{ModuleCapability, ModuleManifest, ModulePermission, MODULE_ABI_VERSION};
pub use store::{migrations as module_host_migrations, InstalledModule, MIGRATIONS};
pub use tokens::{Denial, ModuleGrant, TokenRegistry};

#[cfg(test)]
mod export {
    use ts_rs::{Config, TS};

    /// Writes the TypeScript bindings consumed by `@orkestr/module-sdk`.
    #[test]
    fn export_bindings() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/module-sdk/src/generated");
        let cfg = Config::from_env().with_large_int("number").with_out_dir(dir);
        macro_rules! all {
            ($($t:ty),* $(,)?) => { $( <$t as TS>::export_all(&cfg).expect(stringify!($t)); )* };
        }
        all!(
            crate::manifest::ModuleManifest,
            crate::store::InstalledModule,
            crate::host::ExternalModuleStatus,
            crate::host::ModulePreview,
            crate::host::ModuleHostEvent,
        );
    }
}
