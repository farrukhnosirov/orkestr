//! `orkestr-module.json`: the manifest of an external module (ABI 1).
//!
//! ```json
//! {
//!   "id": "acme.hello", "name": "Hello", "version": "1.0.0", "publisher": "Acme", "abi": 1,
//!   "backend": { "command": "node", "args": ["backend/main.mjs"], "memoryMb": 256 },
//!   "ui": { "entry": "index.html" },
//!   "permissions": [
//!     { "capability": "backend", "reason": "Runs a Node.js helper" },
//!     { "capability": "rpcRead", "scope": "projects.list", "reason": "Shows your projects" }
//!   ],
//!   "contributes": {
//!     "panels": [{ "id": "main", "title": { "en": "Hello", "ru": "Привет" }, "icon": "sparkles", "entry": "index.html" }],
//!     "commands": [{ "id": "open", "title": "Open Hello", "panel": "main" }]
//!   },
//!   "requires": []
//! }
//! ```
//!
//! UI files live under `ui/` in the package; every UI `entry` is relative to
//! that folder. [`validate`] is strict: unknown fields are refused, ids,
//! versions, scopes and sizes are checked, and (given the package files)
//! every referenced file must exist.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{ModuleError, ModuleResult};

/// The only supported module ABI.
pub const MODULE_ABI_VERSION: u32 = 1;
/// Folder of the UI files inside a package.
pub const UI_DIR: &str = "ui";
/// Default memory cap of a backend process tree.
pub const DEFAULT_BACKEND_MEMORY_MB: u32 = 512;
/// Max memory cap a manifest may ask for.
pub const MAX_BACKEND_MEMORY_MB: u32 = 4096;

/// RPC areas a module can never be granted (security, code installation,
/// remote access, the module system itself).
pub const FORBIDDEN_AREAS: &[&str] = &[
    "modules",
    "secrets",
    "permissions",
    "approvals",
    "remote",
    "devices",
    "push",
    "sync",
    "plugins",
    "marketplace",
    "extensions",
    "node",
    "nodes",
    "auth",
];

/// Text shown to the user: a plain string or a map `language → text`
/// (`{"en": "Hello", "ru": "Привет"}`; `en` is the fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
pub enum LocalizedText {
    /// Same text in every language.
    Plain(String),
    /// Per-language text.
    Localized(BTreeMap<String, String>),
}

impl LocalizedText {
    /// Text for `lang` (then `en`, then any).
    #[must_use]
    pub fn get(&self, lang: &str) -> &str {
        match self {
            Self::Plain(s) => s,
            Self::Localized(m) => {
                m.get(lang).or_else(|| m.get("en")).or_else(|| m.values().next()).map_or("", String::as_str)
            }
        }
    }

    fn check(&self, what: &str, max: usize) -> ModuleResult<()> {
        let texts: Vec<(&str, &str)> = match self {
            Self::Plain(s) => vec![("", s.as_str())],
            Self::Localized(m) => m.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect(),
        };
        if texts.is_empty() {
            return bad(format!("{what}: empty text"));
        }
        for (lang, t) in texts {
            if !lang.is_empty() && (lang.len() > 16 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
                return bad(format!("{what}: invalid language tag `{lang}`"));
            }
            if t.trim().is_empty() || t.chars().count() > max || t.chars().any(char::is_control) {
                return bad(format!("{what}: text must be 1-{max} characters without control characters"));
            }
        }
        Ok(())
    }
}

/// A permission the module asks for (shown at install time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ModuleCapability {
    /// Call Read-class RPC methods matching `scope` (`projects.list`, `projects.*`).
    RpcRead,
    /// Call RPC methods of any class matching `scope` (still never local-only,
    /// admin, step-up or forbidden-area methods).
    RpcWrite,
    /// Receive core events of kind `scope` (`TaskCompleted`, `*`).
    Events,
    /// Show desktop / in-app notifications.
    Notifications,
    /// Run a native backend process with the user's rights (required iff `backend` is set).
    Backend,
}

/// One requested permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModulePermission {
    /// What is asked for.
    pub capability: ModuleCapability,
    /// Method pattern / event kind (see [`ModuleCapability`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scope: Option<String>,
    /// Why (publisher-provided, shown verbatim).
    pub reason: String,
}

/// Native backend process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleBackend {
    /// Program: a bare name looked up on `PATH` (`node`, `python`) or a path
    /// inside the package (`bin/server.exe`). Never absolute, never a shell line.
    pub command: String,
    /// Arguments (passed as a vector, no shell).
    #[serde(default)]
    pub args: Vec<String>,
    /// Memory cap of the whole process tree in MiB (Windows Job Object).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_mb: Option<u32>,
}

impl ModuleBackend {
    /// Effective memory cap in MiB.
    #[must_use]
    pub fn memory_mb(&self) -> u32 {
        self.memory_mb.unwrap_or(DEFAULT_BACKEND_MEMORY_MB)
    }

    /// Whether `command` is a path inside the package (vs. a `PATH` lookup).
    #[must_use]
    pub fn command_is_packaged(&self) -> bool {
        self.command.contains('/')
    }
}

/// Default UI page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleUi {
    /// HTML page relative to `ui/`.
    pub entry: String,
}

/// A dockable panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PanelContribution {
    /// Id unique within the module.
    pub id: String,
    /// Title.
    pub title: LocalizedText,
    /// Icon name of the app icon set (lucide), optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
    /// HTML page relative to `ui/` (default: `ui.entry`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entry: Option<String>,
}

/// A command palette command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandContribution {
    /// Id unique within the module.
    pub id: String,
    /// Title.
    pub title: LocalizedText,
    /// Panel to open; without it the command is sent to the backend
    /// (`command:<id>`), so a backend is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub panel: Option<String>,
}

/// A section of the settings window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsContribution {
    /// Id unique within the module.
    pub id: String,
    /// Title.
    pub title: LocalizedText,
    /// HTML page relative to `ui/`.
    pub entry: String,
}

/// Side of the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StatusBarAlignment {
    /// Left side.
    Left,
    /// Right side.
    #[default]
    Right,
}

/// A status bar item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusBarContribution {
    /// Id unique within the module.
    pub id: String,
    /// Initial text.
    pub text: LocalizedText,
    /// Tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tooltip: Option<LocalizedText>,
    /// Command run on click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<String>,
    /// Side.
    #[serde(default)]
    pub alignment: StatusBarAlignment,
}

/// A voice command: phrases that run a module command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoiceCommandContribution {
    /// Trigger phrases (any language; matched by the voice pipeline).
    pub phrases: Vec<String>,
    /// Command id.
    pub command: String,
}

/// Where a menu item appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MenuLocation {
    /// Main menu "Tools".
    Tools,
    /// Main menu "View".
    View,
    /// Main menu "Help".
    Help,
    /// Context menu of the module's own panels.
    PanelContext,
}

/// A menu item running a module command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuContribution {
    /// Menu.
    pub location: MenuLocation,
    /// Command id.
    pub command: String,
}

/// Everything a module adds to the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleContributions {
    /// Panels.
    #[serde(default)]
    pub panels: Vec<PanelContribution>,
    /// Commands.
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// Settings sections.
    #[serde(default)]
    pub settings: Vec<SettingsContribution>,
    /// Status bar items.
    #[serde(default)]
    pub status_bar: Vec<StatusBarContribution>,
    /// Voice commands.
    #[serde(default)]
    pub voice_commands: Vec<VoiceCommandContribution>,
    /// Menu items.
    #[serde(default)]
    pub menus: Vec<MenuContribution>,
}

/// The manifest (`orkestr-module.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleManifest {
    /// `publisher.name` (lowercase, digits, `-`; at least one dot).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Semver version.
    pub version: String,
    /// Publisher display name.
    pub publisher: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Module ABI (must be [`MODULE_ABI_VERSION`]).
    pub abi: u32,
    /// Supported Orkestr versions (semver requirement, e.g. `>=2.0.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub orkestr: Option<String>,
    /// Native backend process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub backend: Option<ModuleBackend>,
    /// Default UI page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ui: Option<ModuleUi>,
    /// Requested permissions.
    #[serde(default)]
    pub permissions: Vec<ModulePermission>,
    /// Contribution points.
    #[serde(default)]
    pub contributes: ModuleContributions,
    /// Ids of modules (built-in or external) that must be enabled.
    #[serde(default)]
    pub requires: Vec<String>,
}

impl ModuleManifest {
    /// Parses and validates a manifest without package files.
    ///
    /// # Errors
    /// Invalid JSON / manifest.
    pub fn from_json(bytes: &[u8]) -> ModuleResult<Self> {
        let m: Self =
            serde_json::from_slice(bytes).map_err(|e| ModuleError::Package(format!("invalid manifest: {e}")))?;
        validate(&m, None)?;
        Ok(m)
    }

    /// Whether the manifest asks for `cap` (any scope).
    #[must_use]
    pub fn asks(&self, cap: ModuleCapability) -> bool {
        self.permissions.iter().any(|p| p.capability == cap)
    }

    /// Entry page (relative to `ui/`) of panel `id`.
    #[must_use]
    pub fn panel_entry(&self, id: &str) -> Option<&str> {
        let p = self.contributes.panels.iter().find(|p| p.id == id)?;
        p.entry.as_deref().or(self.ui.as_ref().map(|u| u.entry.as_str()))
    }
}

fn bad<T>(m: String) -> ModuleResult<T> {
    Err(ModuleError::Package(m))
}

/// Module id rule: `publisher.name`, lowercase ascii, digits and `-`, 2-8
/// dot-separated parts, max 128 chars (built-in module ids never contain a dot).
#[must_use]
pub fn valid_module_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    id.len() <= 128
        && (2..=8).contains(&parts.len())
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 64
                && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && p.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && !p.ends_with('-')
        })
}

/// Required module id: an external id or a built-in id (`[a-z][a-zA-Z0-9]*`).
#[must_use]
pub fn valid_required_id(id: &str) -> bool {
    valid_module_id(id)
        || (!id.is_empty()
            && id.len() <= 64
            && id.starts_with(|c: char| c.is_ascii_lowercase())
            && id.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Contribution id rule `^[a-z][a-zA-Z0-9-]{0,63}$`.
#[must_use]
pub fn valid_contribution_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn valid_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric())
}

/// RPC method pattern: `area.method` or `area.*`, area not in [`FORBIDDEN_AREAS`].
///
/// # Errors
/// Why the pattern is invalid.
pub fn check_method_pattern(p: &str) -> Result<(), String> {
    let Some((area, verb)) = p.split_once('.') else {
        return Err(format!("`{p}` is not `area.method` or `area.*`"));
    };
    if !valid_ident(area) || !(verb == "*" || valid_ident(verb)) {
        return Err(format!("`{p}` is not `area.method` or `area.*`"));
    }
    if FORBIDDEN_AREAS.contains(&area) {
        return Err(format!("the `{area}` area is never available to modules"));
    }
    Ok(())
}

/// Whether `pattern` (validated by [`check_method_pattern`]) covers `method`.
#[must_use]
pub fn method_matches(pattern: &str, method: &str) -> bool {
    match pattern.strip_suffix(".*") {
        Some(area) => method.split_once('.').is_some_and(|(a, v)| a == area && !v.is_empty()),
        None => pattern == method,
    }
}

fn valid_event_scope(s: &str) -> bool {
    s == "*"
        || (s.len() <= 64
            && s.starts_with(|c: char| c.is_ascii_uppercase())
            && s.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn check_entry(what: &str, entry: &str, files: Option<&BTreeMap<String, Vec<u8>>>) -> ModuleResult<()> {
    let norm =
        orkestr_plugins::package::normalize_entry(entry).map_err(|e| ModuleError::Package(format!("{what}: {e}")))?;
    if norm != entry {
        return bad(format!("{what}: `{entry}` is not a normalized relative path"));
    }
    let lower = entry.to_ascii_lowercase();
    if !(lower.ends_with(".html") || lower.ends_with(".htm")) {
        return bad(format!("{what}: `{entry}` is not an .html page"));
    }
    if let Some(files) = files {
        if !files.contains_key(&format!("{UI_DIR}/{entry}")) {
            return bad(format!("{what}: `{UI_DIR}/{entry}` is not in the package"));
        }
    }
    Ok(())
}

fn unique<'a>(what: &str, ids: impl Iterator<Item = &'a str>) -> ModuleResult<BTreeSet<&'a str>> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !valid_contribution_id(id) || !seen.insert(id) {
            return bad(format!("{what}: invalid or duplicate id `{id}`"));
        }
    }
    Ok(seen)
}

fn limit(what: &str, n: usize, max: usize) -> ModuleResult<()> {
    if n > max {
        return bad(format!("too many {what} ({n}, max {max})"));
    }
    Ok(())
}

/// Validates a manifest; with `files` (normalized package paths) also checks
/// that every referenced file exists.
///
/// # Errors
/// [`ModuleError::Abi`] for another ABI, [`ModuleError::Package`] otherwise.
#[allow(clippy::too_many_lines)]
pub fn validate(m: &ModuleManifest, files: Option<&BTreeMap<String, Vec<u8>>>) -> ModuleResult<()> {
    if m.abi != MODULE_ABI_VERSION {
        return Err(ModuleError::Abi(m.abi));
    }
    if !valid_module_id(&m.id) {
        return bad(format!("invalid module id `{}` (expected `publisher.name`, lowercase)", m.id));
    }
    if semver::Version::parse(&m.version).is_err() {
        return bad(format!("invalid version `{}` (semver)", m.version));
    }
    if let Some(req) = &m.orkestr {
        if req.len() > 64 || semver::VersionReq::parse(req).is_err() {
            return bad(format!("invalid `orkestr` version requirement `{req}`"));
        }
    }
    for (what, v, max) in [("name", &m.name, 100), ("publisher", &m.publisher, 100)] {
        if v.trim().is_empty() || v.chars().count() > max || v.chars().any(char::is_control) {
            return bad(format!("{what} is required (1-{max} characters)"));
        }
    }
    if m.description.chars().count() > 2_000 {
        return bad("description too long (max 2000)".into());
    }

    // --- permissions ---------------------------------------------------------------
    limit("permissions", m.permissions.len(), 64)?;
    let mut perms = HashSet::new();
    for p in &m.permissions {
        if p.reason.trim().is_empty() || p.reason.chars().count() > 500 {
            return bad(format!("permission {:?}: a reason of 1-500 characters is required", p.capability));
        }
        match (p.capability, p.scope.as_deref()) {
            (ModuleCapability::RpcRead | ModuleCapability::RpcWrite, Some(s)) => {
                check_method_pattern(s).map_err(|e| ModuleError::Package(format!("permission scope: {e}")))?;
            }
            (ModuleCapability::Events, Some(s)) if valid_event_scope(s) => {}
            (ModuleCapability::Events, Some(s)) => {
                return bad(format!("permission scope: `{s}` is not an event kind (`TaskCompleted`) or `*`"))
            }
            (ModuleCapability::RpcRead | ModuleCapability::RpcWrite | ModuleCapability::Events, None) => {
                return bad(format!("{:?} permissions need a scope", p.capability))
            }
            (ModuleCapability::Notifications | ModuleCapability::Backend, Some(_)) => {
                return bad(format!("{:?} permissions take no scope", p.capability))
            }
            (ModuleCapability::Notifications | ModuleCapability::Backend, None) => {}
        }
        if !perms.insert((p.capability, p.scope.as_deref())) {
            return bad(format!("duplicate permission {:?} {:?}", p.capability, p.scope));
        }
    }

    // --- backend -------------------------------------------------------------------
    if m.backend.is_some() != m.asks(ModuleCapability::Backend) {
        return bad("`backend` and the `backend` permission go together".into());
    }
    if let Some(b) = &m.backend {
        let c = b.command.as_str();
        if c.is_empty() || c.len() > 260 || c.chars().any(char::is_control) {
            return bad("backend.command: 1-260 characters".into());
        }
        if b.command_is_packaged() {
            let norm = orkestr_plugins::package::normalize_entry(c)
                .map_err(|e| ModuleError::Package(format!("backend.command: {e}")))?;
            if norm != c {
                return bad(format!("backend.command: `{c}` is not a normalized relative path"));
            }
            if files.is_some_and(|f| !f.contains_key(c)) {
                return bad(format!("backend.command: `{c}` is not in the package"));
            }
        } else if !c.chars().all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch)) || c.starts_with('.') {
            return bad(format!(
                "backend.command: `{c}` must be a program name (`node`) or a path inside the package (`bin/app`)"
            ));
        }
        limit("backend.args", b.args.len(), 64)?;
        if b.args.iter().any(|a| a.len() > 4096 || a.contains('\0')) {
            return bad("backend.args: max 4096 characters each, no NUL".into());
        }
        if let Some(mb) = b.memory_mb {
            if !(16..=MAX_BACKEND_MEMORY_MB).contains(&mb) {
                return bad(format!("backend.memoryMb must be 16-{MAX_BACKEND_MEMORY_MB}"));
            }
        }
    }

    // --- ui + contributions ------------------------------------------------------
    if let Some(ui) = &m.ui {
        check_entry("ui.entry", &ui.entry, files)?;
    }
    let c = &m.contributes;
    limit("panels", c.panels.len(), 32)?;
    limit("commands", c.commands.len(), 128)?;
    limit("settings", c.settings.len(), 32)?;
    limit("statusBar items", c.status_bar.len(), 16)?;
    limit("voiceCommands", c.voice_commands.len(), 64)?;
    limit("menus", c.menus.len(), 64)?;
    let panels = unique("panels", c.panels.iter().map(|p| p.id.as_str()))?;
    for p in &c.panels {
        p.title.check(&format!("panel `{}` title", p.id), 100)?;
        if let Some(icon) = &p.icon {
            if icon.is_empty() || icon.len() > 64 || !icon.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-') {
                return bad(format!("panel `{}`: invalid icon name `{icon}`", p.id));
            }
        }
        match (&p.entry, &m.ui) {
            (Some(e), _) => check_entry(&format!("panel `{}` entry", p.id), e, files)?,
            (None, Some(_)) => {}
            (None, None) => return bad(format!("panel `{}` has no entry and there is no `ui.entry`", p.id)),
        }
    }
    let commands = unique("commands", c.commands.iter().map(|x| x.id.as_str()))?;
    for cmd in &c.commands {
        cmd.title.check(&format!("command `{}` title", cmd.id), 100)?;
        match &cmd.panel {
            Some(p) if !panels.contains(p.as_str()) => {
                return bad(format!("command `{}`: unknown panel `{p}`", cmd.id))
            }
            None if m.backend.is_none() => {
                return bad(format!("command `{}` opens no panel, so it needs a backend", cmd.id))
            }
            _ => {}
        }
    }
    unique("settings", c.settings.iter().map(|s| s.id.as_str()))?;
    for s in &c.settings {
        s.title.check(&format!("settings `{}` title", s.id), 100)?;
        check_entry(&format!("settings `{}` entry", s.id), &s.entry, files)?;
    }
    unique("statusBar", c.status_bar.iter().map(|s| s.id.as_str()))?;
    for s in &c.status_bar {
        s.text.check(&format!("statusBar `{}` text", s.id), 60)?;
        if let Some(t) = &s.tooltip {
            t.check(&format!("statusBar `{}` tooltip", s.id), 200)?;
        }
        if let Some(cmd) = &s.command {
            if !commands.contains(cmd.as_str()) {
                return bad(format!("statusBar `{}`: unknown command `{cmd}`", s.id));
            }
        }
    }
    for v in &c.voice_commands {
        if !commands.contains(v.command.as_str()) {
            return bad(format!("voiceCommands: unknown command `{}`", v.command));
        }
        if v.phrases.is_empty() || v.phrases.len() > 10 {
            return bad(format!("voiceCommands `{}`: 1-10 phrases", v.command));
        }
        if v.phrases.iter().any(|p| p.trim().is_empty() || p.chars().count() > 100 || p.chars().any(char::is_control)) {
            return bad(format!("voiceCommands `{}`: phrases must be 1-100 characters", v.command));
        }
    }
    let mut menus = HashSet::new();
    for menu in &c.menus {
        if !commands.contains(menu.command.as_str()) {
            return bad(format!("menus: unknown command `{}`", menu.command));
        }
        if !menus.insert((menu.location as u8, menu.command.as_str())) {
            return bad(format!("menus: `{}` is listed twice in one menu", menu.command));
        }
    }

    // --- requires ------------------------------------------------------------------
    limit("requires", m.requires.len(), 32)?;
    let mut req = HashSet::new();
    for r in &m.requires {
        if !valid_required_id(r) || r == &m.id || !req.insert(r.as_str()) {
            return bad(format!("requires: invalid, duplicate or self reference `{r}`"));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> ModuleManifest {
        serde_json::from_value(serde_json::json!({
            "id": "acme.hello",
            "name": "Hello",
            "version": "1.0.0",
            "publisher": "Acme",
            "abi": 1,
            "orkestr": ">=2.0.0",
            "backend": { "command": "node", "args": ["backend/main.mjs"], "memoryMb": 256 },
            "ui": { "entry": "index.html" },
            "permissions": [
                { "capability": "backend", "reason": "Runs a Node.js helper" },
                { "capability": "rpcRead", "scope": "projects.list", "reason": "Shows your projects" },
                { "capability": "events", "scope": "TaskCompleted", "reason": "Counts finished tasks" }
            ],
            "contributes": {
                "panels": [{ "id": "main", "title": { "en": "Hello", "ru": "Привет" }, "icon": "sparkles" }],
                "commands": [
                    { "id": "open", "title": "Open Hello", "panel": "main" },
                    { "id": "greet", "title": { "en": "Greet", "ru": "Поприветствовать" } }
                ],
                "settings": [{ "id": "general", "title": "Hello", "entry": "settings.html" }],
                "statusBar": [{ "id": "count", "text": "Hello", "command": "open" }],
                "voiceCommands": [{ "phrases": ["say hello", "скажи привет"], "command": "greet" }],
                "menus": [{ "location": "tools", "command": "open" }]
            },
            "requires": ["monitor"]
        }))
        .unwrap()
    }

    fn with(f: impl FnOnce(&mut serde_json::Value)) -> ModuleResult<()> {
        let mut v = serde_json::to_value(sample()).unwrap();
        f(&mut v);
        let m: ModuleManifest =
            serde_json::from_value(v).map_err(|e| ModuleError::Package(format!("invalid manifest: {e}")))?;
        validate(&m, None)
    }

    #[test]
    fn sample_is_valid_and_roundtrips() {
        let m = sample();
        validate(&m, None).unwrap();
        let back = ModuleManifest::from_json(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(back, m);
        assert_eq!(m.panel_entry("main"), Some("index.html"));
        assert_eq!(m.contributes.panels[0].title.get("ru"), "Привет");
        assert_eq!(m.contributes.panels[0].title.get("de"), "Hello");
    }

    type Mutation = Box<dyn FnOnce(&mut serde_json::Value)>;

    #[test]
    fn strict_validation_rejects_bad_manifests() {
        use serde_json::json;
        let cases: Vec<(&str, Mutation)> = vec![
            ("abi", Box::new(|v| v["abi"] = json!(2))),
            ("id", Box::new(|v| v["id"] = json!("Hello"))),
            ("id-nodot", Box::new(|v| v["id"] = json!("hello"))),
            ("version", Box::new(|v| v["version"] = json!("1.0"))),
            ("orkestr", Box::new(|v| v["orkestr"] = json!("not a range"))),
            ("unknown-field", Box::new(|v| v["evil"] = json!(true))),
            ("name", Box::new(|v| v["name"] = json!(" "))),
            ("forbidden-area", Box::new(|v| v["permissions"][1]["scope"] = json!("secrets.get"))),
            ("global-wildcard", Box::new(|v| v["permissions"][1]["scope"] = json!("*"))),
            (
                "no-scope",
                Box::new(|v| {
                    v["permissions"][1].as_object_mut().unwrap().remove("scope");
                }),
            ),
            ("no-reason", Box::new(|v| v["permissions"][1]["reason"] = json!(""))),
            ("event-scope", Box::new(|v| v["permissions"][2]["scope"] = json!("task completed"))),
            (
                "backend-without-permission",
                Box::new(|v| {
                    v["permissions"].as_array_mut().unwrap().remove(0);
                }),
            ),
            ("absolute-command", Box::new(|v| v["backend"]["command"] = json!("C:/Windows/system32/cmd.exe"))),
            ("traversal-command", Box::new(|v| v["backend"]["command"] = json!("../evil/run.exe"))),
            ("shell-command", Box::new(|v| v["backend"]["command"] = json!("node; rm -rf /"))),
            ("memory", Box::new(|v| v["backend"]["memoryMb"] = json!(100_000))),
            ("entry-traversal", Box::new(|v| v["ui"]["entry"] = json!("../index.html"))),
            ("entry-not-html", Box::new(|v| v["ui"]["entry"] = json!("index.js"))),
            (
                "dup-panel",
                Box::new(|v| v["contributes"]["panels"] = json!([{"id":"a","title":"A"},{"id":"a","title":"B"}])),
            ),
            ("unknown-panel", Box::new(|v| v["contributes"]["commands"][0]["panel"] = json!("nope"))),
            ("unknown-command", Box::new(|v| v["contributes"]["menus"][0]["command"] = json!("nope"))),
            ("voice-empty", Box::new(|v| v["contributes"]["voiceCommands"][0]["phrases"] = json!([]))),
            ("bad-lang", Box::new(|v| v["contributes"]["panels"][0]["title"] = json!({"e n": "x"}))),
            ("self-require", Box::new(|v| v["requires"] = json!(["acme.hello"]))),
            ("bad-require", Box::new(|v| v["requires"] = json!(["../x"]))),
        ];
        for (name, f) in cases {
            assert!(with(f).is_err(), "case `{name}` should be rejected");
        }
        // A command without panel needs a backend.
        let mut m = sample();
        m.backend = None;
        m.permissions.retain(|p| p.capability != ModuleCapability::Backend);
        assert!(matches!(validate(&m, None), Err(ModuleError::Package(s)) if s.contains("needs a backend")));
        assert!(matches!(with(|v| v["abi"] = serde_json::json!(2)), Err(ModuleError::Abi(2))));
    }

    #[test]
    fn files_are_checked_when_given() {
        let m = sample();
        let mut files = BTreeMap::new();
        assert!(validate(&m, Some(&files)).is_err());
        files.insert("ui/index.html".to_owned(), b"<p>".to_vec());
        files.insert("ui/settings.html".to_owned(), b"<p>".to_vec());
        validate(&m, Some(&files)).unwrap();
        let mut packaged = m.clone();
        packaged.backend.as_mut().unwrap().command = "bin/app.exe".into();
        assert!(validate(&packaged, Some(&files)).is_err());
        files.insert("bin/app.exe".to_owned(), b"MZ".to_vec());
        validate(&packaged, Some(&files)).unwrap();
    }

    #[test]
    fn method_patterns() {
        assert!(check_method_pattern("projects.list").is_ok());
        assert!(check_method_pattern("projects.*").is_ok());
        assert!(check_method_pattern("*").is_err());
        assert!(check_method_pattern("modules.list").is_err());
        assert!(check_method_pattern("projects.").is_err());
        assert!(method_matches("projects.*", "projects.list"));
        assert!(!method_matches("projects.*", "projectsx.list"));
        assert!(!method_matches("projects.list", "projects.listAll"));
        assert!(valid_required_id("claudeCode") && valid_required_id("acme.other") && !valid_required_id("Claude"));
    }
}
