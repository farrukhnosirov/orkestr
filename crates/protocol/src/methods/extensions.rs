//! `extensions.*` — VS Code extensions in Orkestr's own editor (ADR-0025).
//!
//! Extensions come from **Open VSX** (`https://open-vsx.org`) or from a local
//! `.vsix` file chosen by the user; the Microsoft Visual Studio Marketplace is
//! never contacted (its terms forbid non-Microsoft products).
//!
//! Extensions are **untrusted content**. Orkestr reads their declarative
//! contributions as data — color themes, file icon themes, TextMate grammars,
//! language configurations and snippets — and never executes their
//! JavaScript. Everything else (commands, views, debuggers, activation code,
//! keybindings, settings) is reported as "needs full VS Code". Language
//! servers bundled with an extension run only through `lsp.*` after an
//! explicit user approval.
//!
//! Paths inside contributions are relative to the extension root and use `/`.
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_extensions::api::extensions`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `ExtensionsChanged` event payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionsChangedPayload {
    /// `installed`, `uninstalled`, `enabled`, `disabled`, `prefs`.
    pub reason: String,
    /// Affected extension.
    pub extension_id: Option<String>,
}

/// Install phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ExtensionInstallPhase {
    /// Downloading the `.vsix`.
    Downloading,
    /// Verifying the SHA-256 checksum.
    Verifying,
    /// Unpacking.
    Extracting,
    /// Installed.
    Done,
    /// Failed (see `error`).
    Failed,
}

/// `ExtensionInstallProgress` event payload (ephemeral).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionInstallProgressPayload {
    /// `namespace.name` (lowercase) or the `.vsix` file name.
    pub key: String,
    /// Phase.
    pub phase: ExtensionInstallPhase,
    /// Bytes received.
    pub received: u64,
    /// Expected bytes, when known.
    pub total: Option<u64>,
    /// Error message for `failed`.
    pub error: Option<String>,
}
