//! `marketplace.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::marketplace` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::marketplace::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Configured registry sources.
    Sources, "marketplace.sources", Empty, SourcesResult);
rpc_method!(/// Adds a directory / HTTP source (local only).
    AddSource, "marketplace.addSource", AddSourceParams, SourceResult);
rpc_method!(/// Removes a source.
    RemoveSource, "marketplace.removeSource", SourceIdParams, Empty);
rpc_method!(/// Fetches and verifies indexes.
    Refresh, "marketplace.refresh", RefreshSourcesParams, SourcesResult);
rpc_method!(/// Searches verified indexes.
    Search, "marketplace.search", MarketplaceSearchParams, MarketplaceSearchResult);
rpc_method!(/// Package details.
    Get, "marketplace.get", GetEntryParams, EntryDetailsResult);
rpc_method!(/// Installs a package (local only).
    Install, "marketplace.install", InstallEntryParams, InstallEntryResult);
rpc_method!(/// Publishes a local package (local only).
    Publish, "marketplace.publish", PublishPackageParams, PublishPackageResult);
rpc_method!(/// Publisher keys.
    Keys, "marketplace.keys", Empty, KeysResult);
rpc_method!(/// Trusts (pins) a publisher key (local only).
    TrustKey, "marketplace.trustKey", TrustKeyParams, KeyResult);
rpc_method!(/// Removes trust from a publisher key.
    UntrustKey, "marketplace.untrustKey", KeyIdParams, KeyResult);
rpc_method!(/// Packages installed from registries (with update / revocation state).
    Installed, "marketplace.installed", Empty, InstalledResult);
rpc_method!(/// Uninstalls a package installed from a registry (local only).
    Uninstall, "marketplace.uninstall", UninstallEntryParams, Empty);

/// Every `marketplace.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Sources>(MethodPolicy::read()),
        ModuleMethod::of::<AddSource>(MethodPolicy::local()),
        ModuleMethod::of::<RemoveSource>(MethodPolicy::local()),
        ModuleMethod::of::<Refresh>(verb_default("marketplace.refresh")),
        ModuleMethod::of::<Search>(verb_default("marketplace.search")),
        ModuleMethod::of::<Get>(verb_default("marketplace.get")),
        ModuleMethod::of::<Install>(MethodPolicy::local()),
        ModuleMethod::of::<Publish>(MethodPolicy::local()),
        ModuleMethod::of::<Keys>(MethodPolicy::read()),
        ModuleMethod::of::<TrustKey>(MethodPolicy::local()),
        ModuleMethod::of::<UntrustKey>(MethodPolicy::local()),
        ModuleMethod::of::<Installed>(MethodPolicy::read()),
        ModuleMethod::of::<Uninstall>(MethodPolicy::local()),
    ]
}
