//! `plugins.*` method markers and access policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay
//! in `orkestr_protocol::methods::plugins` (re-exported here): other domain
//! crates and the event payloads share them; ts-rs exports them under
//! unchanged file names.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::plugins::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Installed plugins.
    List, "plugins.list", ListPluginsParams, ListPluginsResult);
rpc_method!(/// One plugin.
    Get, "plugins.get", PluginIdParams, PluginResult);
rpc_method!(/// Installs a signed `.orkp` package (local only).
    Install, "plugins.install", InstallPluginParams, InstallPluginResult);
rpc_method!(/// Decides requested permissions (local only).
    Grant, "plugins.grant", GrantPluginParams, PluginResult);
rpc_method!(/// Uninstalls a plugin.
    Uninstall, "plugins.uninstall", PluginIdParams, Empty);
rpc_method!(/// Enables a plugin (local only).
    Enable, "plugins.enable", PluginStateParams, PluginResult);
rpc_method!(/// Disables a plugin (emergency class).
    Disable, "plugins.disable", PluginStateParams, PluginResult);
rpc_method!(/// Global kill switch: stops every running call and kills every plugin.
    KillAll, "plugins.killAll", KillAllPluginsParams, KillAllPluginsResult);
rpc_method!(/// Safe mode on/off (local only).
    SetSafeMode, "plugins.setSafeMode", SetSafeModeParams, SafeModeResult);
rpc_method!(/// Invokes a plugin tool directly.
    Invoke, "plugins.invoke", InvokePluginParams, InvokePluginResult);
rpc_method!(/// Plugin log lines.
    Logs, "plugins.logs", PluginLogsParams, PluginLogsResult);

/// Every `plugins.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<List>(verb_default("plugins.list")),
        ModuleMethod::of::<Get>(verb_default("plugins.get")),
        ModuleMethod::of::<Install>(MethodPolicy::local()),
        ModuleMethod::of::<Grant>(MethodPolicy::local()),
        ModuleMethod::of::<Uninstall>(verb_default("plugins.uninstall")),
        ModuleMethod::of::<Enable>(MethodPolicy::local()),
        ModuleMethod::of::<Disable>(MethodPolicy::emergency()),
        ModuleMethod::of::<KillAll>(MethodPolicy::emergency()),
        ModuleMethod::of::<SetSafeMode>(MethodPolicy::local()),
        ModuleMethod::of::<Invoke>(MethodPolicy::expensive()),
        ModuleMethod::of::<Logs>(verb_default("plugins.logs")),
    ]
}
