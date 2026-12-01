// Shared by `build.rs` (`include!`) and the crate's tests: every command in
// `generate_handler!` (lib.rs) must be listed here. `tauri_build` then
// generates `allow-<command>` / `deny-<command>` permissions, and a command is
// callable only from windows whose capability grants it (capabilities/*.json).
// Without this list Tauri allows every app command from every window.

/// App (shell) commands, in `generate_handler!` order.
pub const APP_COMMANDS: &[&str] = &[
    "core_connection",
    "shell_set_prefs",
    "shell_quit",
    "app_restart",
    "set_ui_language",
    "window_list_monitors",
    "window_open_panel",
    "window_close_panel",
    "window_redock_panel",
    "window_list_panels",
    "window_main_placement",
    "window_move_to_monitor",
    "window_reconcile",
    "window_exclude_from_capture",
    "hud_show",
    "hud_hide",
    "hud_toggle",
    "hud_collapse",
    "hud_expand",
    "orb_show",
    "orb_hide",
    "orb_toggle_hub",
    "orb_reset_position",
    "orb_set_shape",
    "orb_set_layout",
    "orb_to_main",
    "vscode_window_open",
    "vscode_window_close",
    "vscode_window_reload",
    "vscode_window_is_open",
    "vscode_open_external",
    "widget_document",
    "updates_status",
    "updates_set_settings",
    "updates_check",
    "updates_download",
    "updates_cancel",
    "updates_install",
    "updates_backup_now",
];
