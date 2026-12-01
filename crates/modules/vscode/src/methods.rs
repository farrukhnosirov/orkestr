//! `vscode.*` method markers and policies (moved out of `orkestr-protocol`,
//! Orkestr 2.0 stage 3; types: `orkestr_protocol::methods::vscode`). The
//! embedded VS Code server runs host processes and extension code: the whole
//! area is local-only.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::vscode::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `vscode.status`.
    Status, "vscode.status", Empty, VsCodeStatus
);
rpc_method!(
    /// `vscode.checkUpdate` — latest release for this host (network).
    CheckUpdate, "vscode.checkUpdate", Empty, VsCodeRelease
);
rpc_method!(
    /// `vscode.install` — download, verify and unpack (runs in the background).
    Install, "vscode.install", VsCodeInstallParams, VsCodeStatus
);
rpc_method!(
    /// `vscode.cancelInstall`.
    CancelInstall, "vscode.cancelInstall", Empty, VsCodeStatus
);
rpc_method!(
    /// `vscode.uninstall` — stops the server and removes the package (keeps settings and extensions unless `purge`).
    Uninstall, "vscode.uninstall", VsCodeUninstallParams, VsCodeStatus
);
rpc_method!(
    /// `vscode.start`.
    Start, "vscode.start", VsCodeStartParams, VsCodeStartResult
);
rpc_method!(
    /// `vscode.stop`.
    Stop, "vscode.stop", Empty, VsCodeStatus
);
rpc_method!(
    /// `vscode.keepAlive` — a VS Code view is open (resets the idle auto-stop timer).
    KeepAlive, "vscode.keepAlive", Empty, Empty
);
rpc_method!(
    /// `vscode.setConfig`.
    SetConfig, "vscode.setConfig", VsCodeConfigPatch, VsCodeStatus
);
rpc_method!(
    /// `vscode.logs`.
    Logs, "vscode.logs", Empty, VsCodeLogsResult
);
rpc_method!(
    /// `vscode.commands` — installed extensions with their commands, view containers and settings.
    Commands, "vscode.commands", VsCodeCommandsParams, VsCodeCommandsResult
);
rpc_method!(
    /// `vscode.execute` — runs a command in the VS Code window (audited; dangerous ones need `confirmed`).
    Execute, "vscode.execute", VsCodeExecuteParams, VsCodeExecuteResult
);
rpc_method!(
    /// `vscode.openView` — focuses an extension's view container (or its settings).
    OpenView, "vscode.openView", VsCodeOpenViewParams, VsCodeExecuteResult
);
rpc_method!(
    /// `vscode.openFile` — opens a file at a line in the VS Code window.
    OpenFile, "vscode.openFile", VsCodeOpenFileParams, VsCodeExecuteResult
);
rpc_method!(
    /// `vscode.tasks` — tasks of the workspace open in VS Code.
    Tasks, "vscode.tasks", VsCodeTasksParams, VsCodeTasksResult
);
rpc_method!(
    /// `vscode.runTask` — runs a VS Code task (needs `confirmed`).
    RunTask, "vscode.runTask", VsCodeRunTaskParams, VsCodeExecuteResult
);
rpc_method!(
    /// `vscode.listExtensions` — extensions installed in Orkestr's VS Code.
    ListExtensions, "vscode.listExtensions", Empty, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.installExtension` — installs an Open VSX extension (server CLI).
    InstallExtension, "vscode.installExtension", VsCodeInstallExtensionParams, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.uninstallExtension` — removes an extension from Orkestr's VS Code.
    UninstallExtension, "vscode.uninstallExtension", VsCodeExtensionIdParams, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.installVsix` — installs a local `.vsix` package (server CLI).
    InstallVsix, "vscode.installVsix", VsCodeInstallVsixParams, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.updateExtensions` — updates every installed extension from Open VSX.
    UpdateExtensions, "vscode.updateExtensions", Empty, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.setExtensionEnabled` — enables / disables an extension (applied on the next server start).
    SetExtensionEnabled, "vscode.setExtensionEnabled", VsCodeSetExtensionEnabledParams, VsCodeExtensionsResult
);
rpc_method!(
    /// `vscode.syncTheme` — applies Orkestr's theme colors to the connected VS Code workbench.
    SyncTheme, "vscode.syncTheme", VsCodeSyncThemeParams, Empty
);

/// Every method of the area with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Status>(MethodPolicy::local()),
        ModuleMethod::of::<CheckUpdate>(MethodPolicy::local()),
        ModuleMethod::of::<Install>(MethodPolicy::local()),
        ModuleMethod::of::<CancelInstall>(MethodPolicy::local()),
        ModuleMethod::of::<Uninstall>(MethodPolicy::local()),
        ModuleMethod::of::<Start>(MethodPolicy::local()),
        ModuleMethod::of::<Stop>(MethodPolicy::local()),
        ModuleMethod::of::<KeepAlive>(MethodPolicy::local()),
        ModuleMethod::of::<SetConfig>(MethodPolicy::local()),
        ModuleMethod::of::<Logs>(MethodPolicy::local()),
        ModuleMethod::of::<Commands>(MethodPolicy::local()),
        ModuleMethod::of::<Execute>(MethodPolicy::local()),
        ModuleMethod::of::<OpenView>(MethodPolicy::local()),
        ModuleMethod::of::<OpenFile>(MethodPolicy::local()),
        ModuleMethod::of::<Tasks>(MethodPolicy::local()),
        ModuleMethod::of::<RunTask>(MethodPolicy::local()),
        ModuleMethod::of::<ListExtensions>(MethodPolicy::local()),
        ModuleMethod::of::<InstallExtension>(MethodPolicy::local()),
        ModuleMethod::of::<UninstallExtension>(MethodPolicy::local()),
        ModuleMethod::of::<InstallVsix>(MethodPolicy::local()),
        ModuleMethod::of::<UpdateExtensions>(MethodPolicy::local()),
        ModuleMethod::of::<SetExtensionEnabled>(MethodPolicy::local()),
        ModuleMethod::of::<SyncTheme>(MethodPolicy::local()),
    ]
}
