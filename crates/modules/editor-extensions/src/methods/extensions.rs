//! `extensions.*` method markers and policies (moved out of `orkestr-protocol`,
//! Orkestr 2.0 stage 3; types: `orkestr_protocol::methods::extensions`).
//! Host-wide installs: the whole area is local-only.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::extensions::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `extensions.search` — Open VSX search.
    Search, "extensions.search", SearchExtensionsParams, SearchExtensionsResult
);
rpc_method!(
    /// `extensions.details` — Open VSX details + README + contributions.
    Details, "extensions.details", MarketplaceRef, MarketplaceDetails
);
rpc_method!(
    /// `extensions.icon` — Open VSX icon as a `data:` URL.
    Icon, "extensions.icon", ExtensionIconParams, ExtensionIconResult
);
rpc_method!(
    /// `extensions.install` — download from Open VSX (SHA-256 verified) and install.
    Install, "extensions.install", InstallExtensionParams, InstalledExtensionResult
);
rpc_method!(
    /// `extensions.installVsix` — install a local `.vsix`.
    InstallVsix, "extensions.installVsix", InstallVsixParams, InstalledExtensionResult
);
rpc_method!(
    /// `extensions.list` — installed extensions.
    List, "extensions.list", Empty, ListExtensionsResult
);
rpc_method!(
    /// `extensions.setEnabled`.
    SetEnabled, "extensions.setEnabled", SetExtensionEnabledParams, InstalledExtensionResult
);
rpc_method!(
    /// `extensions.uninstall`.
    Uninstall, "extensions.uninstall", ExtensionIdParams, Empty
);
rpc_method!(
    /// `extensions.readme` — README of an installed extension.
    Readme, "extensions.readme", ExtensionIdParams, ExtensionReadmeResult
);
rpc_method!(
    /// `extensions.theme` — resolved color theme.
    Theme, "extensions.theme", ThemeRef, ResolvedTheme
);
rpc_method!(
    /// `extensions.iconTheme` — resolved file icon theme.
    IconTheme, "extensions.iconTheme", ThemeRef, ResolvedIconTheme
);
rpc_method!(
    /// `extensions.readAsset` — grammar / icon / font file of an enabled extension.
    ReadAsset, "extensions.readAsset", ReadExtensionAssetParams, ExtensionAssetResult
);
rpc_method!(
    /// `extensions.languageConfig` — parsed language configuration.
    LanguageConfig, "extensions.languageConfig", ExtensionFileParams, LanguageConfigResult
);
rpc_method!(
    /// `extensions.snippets` — parsed snippets file.
    Snippets, "extensions.snippets", ExtensionFileParams, SnippetsResult
);
rpc_method!(
    /// `extensions.getPrefs` — editor theme / icon theme.
    GetPrefs, "extensions.getPrefs", Empty, EditorPrefs
);
rpc_method!(
    /// `extensions.setPrefs`.
    SetPrefs, "extensions.setPrefs", EditorPrefs, EditorPrefs
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Search>(MethodPolicy::local()),
        ModuleMethod::of::<Details>(MethodPolicy::local()),
        ModuleMethod::of::<Icon>(MethodPolicy::local()),
        ModuleMethod::of::<Install>(MethodPolicy::local()),
        ModuleMethod::of::<InstallVsix>(MethodPolicy::local()),
        ModuleMethod::of::<List>(MethodPolicy::local()),
        ModuleMethod::of::<SetEnabled>(MethodPolicy::local()),
        ModuleMethod::of::<Uninstall>(MethodPolicy::local()),
        ModuleMethod::of::<Readme>(MethodPolicy::local()),
        ModuleMethod::of::<Theme>(MethodPolicy::local()),
        ModuleMethod::of::<IconTheme>(MethodPolicy::local()),
        ModuleMethod::of::<ReadAsset>(MethodPolicy::local()),
        ModuleMethod::of::<LanguageConfig>(MethodPolicy::local()),
        ModuleMethod::of::<Snippets>(MethodPolicy::local()),
        ModuleMethod::of::<GetPrefs>(MethodPolicy::local()),
        ModuleMethod::of::<SetPrefs>(MethodPolicy::local()),
    ]
}
