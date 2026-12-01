//! # orkestr-trust
//!
//! The publisher trust chain shared by the plugin host (`orkestr-plugins`),
//! the marketplace and external modules (`orkestr-module-host`), split out of
//! `orkestr-plugins` (Orkestr 2.0 stage 3) so the core keeps the trust store
//! of external modules without linking the wasm plugin host:
//!
//! * [`signing`]: publisher key pairs, ed25519 signatures, the [`TrustStore`];
//! * [`archive`]: safe zip reading / writing, confined extraction and the
//!   package signature check ([`archive::verify_signature`]);
//! * [`MIGRATIONS`]: `plugins_0001_init` (the plugin tables and
//!   `plugins_trusted_keys`, one historic migration);
//! * [`PluginError`]: the error type of this layer and of the plugin host.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod archive;
pub mod error;
pub mod signing;

use orkestr_storage::Migration;

pub use error::PluginError;
pub use signing::{PackageSignature, PublisherKeyPair, SignerInfo, TrustStore, TrustedKey};

/// The plugin host's tables and the publisher trust table (`plugins_trusted_keys`),
/// one historic migration (owner `plugins`; never edit, never reorder). The core
/// applies it at its old place in `orkestr_core::migrations::all()`.
pub const MIGRATIONS: &[Migration] = &[Migration {
    id: "plugins_0001_init",
    owner: "plugins",
    up: r"
CREATE TABLE plugins_installed (
    id TEXT PRIMARY KEY,
    package_id TEXT NOT NULL UNIQUE,
    doc TEXT NOT NULL,
    installed_at TEXT NOT NULL
);
CREATE TABLE plugins_kv (
    plugin_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (plugin_id, key)
);
CREATE TABLE plugins_logs (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    plugin_id TEXT NOT NULL,
    ts TEXT NOT NULL,
    level TEXT NOT NULL,
    message TEXT NOT NULL
);
CREATE INDEX plugins_logs_plugin ON plugins_logs(plugin_id, seq);
CREATE TABLE plugins_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE plugins_trusted_keys (
    key_id TEXT PRIMARY KEY,
    public_key TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    source TEXT NOT NULL,
    added_at TEXT NOT NULL
);
",
    down: r"
DROP TABLE IF EXISTS plugins_trusted_keys;
DROP TABLE IF EXISTS plugins_meta;
DROP INDEX IF EXISTS plugins_logs_plugin;
DROP TABLE IF EXISTS plugins_logs;
DROP TABLE IF EXISTS plugins_kv;
DROP TABLE IF EXISTS plugins_installed;
",
}];

/// [`MIGRATIONS`] as a vector.
#[must_use]
pub fn migrations() -> Vec<Migration> {
    MIGRATIONS.to_vec()
}
