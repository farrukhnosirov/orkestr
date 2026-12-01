//! Persistence of installed external modules. Tables are prefixed
//! `ext_modules_`; [`MIGRATIONS`] is composed by the core's migration list
//! (never reorder, never edit an applied one). The trust store table
//! (`plugins_trusted_keys`) belongs to `orkestr-trust` (migration `plugins_0001_init`).

use chrono::{DateTime, Utc};
use orkestr_storage::rusqlite::{params, OptionalExtension};
use orkestr_storage::{Db, Migration, StorageError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::ModuleResult;
use crate::manifest::ModuleManifest;

/// Migrations owned by this crate (owner `module-host`).
pub const MIGRATIONS: &[Migration] = &[Migration {
    id: "ext_modules_0001_init",
    owner: "module-host",
    up: r"
CREATE TABLE ext_modules_installed (
    id TEXT PRIMARY KEY,
    version TEXT NOT NULL,
    doc TEXT NOT NULL,
    installed_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
",
    down: r"
DROP TABLE IF EXISTS ext_modules_installed;
",
}];

/// [`MIGRATIONS`] as a vector.
#[must_use]
pub fn migrations() -> Vec<Migration> {
    MIGRATIONS.to_vec()
}

/// One installed module as persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModule {
    /// Manifest (its permissions were accepted by the user at install).
    pub manifest: ModuleManifest,
    /// Enabled by the user.
    pub enabled: bool,
    /// Quarantine reason (set after repeated crashes; cleared by enabling again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub quarantined: Option<String>,
    /// Signer key id (`None` = unsigned dev package).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_key_id: Option<String>,
    /// Signer fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signer_fingerprint: Option<String>,
    /// Whether the signer was trusted at install (false = dev mode install).
    #[serde(default)]
    pub trusted: bool,
    /// sha256 of the installed package.
    pub sha256: String,
    /// First install.
    #[ts(type = "string")]
    pub installed_at: DateTime<Utc>,
    /// Last install / update.
    #[ts(type = "string")]
    pub updated_at: DateTime<Utc>,
}

/// Typed access to the module table.
#[derive(Clone, Debug)]
pub struct ModuleStore {
    db: Db,
}

impl ModuleStore {
    /// Store over the migrated database.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Inserts or replaces a module.
    ///
    /// # Errors
    /// Storage.
    pub async fn save(&self, m: &InstalledModule) -> ModuleResult<()> {
        let doc = serde_json::to_string(m).map_err(StorageError::Json)?;
        let (id, version) = (m.manifest.id.clone(), m.manifest.version.clone());
        let (installed, updated) = (m.installed_at.to_rfc3339(), m.updated_at.to_rfc3339());
        self.db
            .call(move |c| {
                c.execute(
                    "INSERT INTO ext_modules_installed (id, version, doc, installed_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET version = excluded.version, doc = excluded.doc, updated_at = excluded.updated_at",
                    params![id, version, doc, installed, updated],
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// One module.
    ///
    /// # Errors
    /// Storage / corrupt row.
    pub async fn get(&self, id: &str) -> ModuleResult<Option<InstalledModule>> {
        let id = id.to_owned();
        let doc: Option<String> = self
            .db
            .call(move |c| {
                Ok(c.query_row("SELECT doc FROM ext_modules_installed WHERE id = ?1", [id], |r| r.get(0)).optional()?)
            })
            .await?;
        doc.map(|d| serde_json::from_str(&d).map_err(|e| StorageError::Json(e).into())).transpose()
    }

    /// Every module, by id.
    ///
    /// # Errors
    /// Storage / corrupt row.
    pub async fn list(&self) -> ModuleResult<Vec<InstalledModule>> {
        let docs: Vec<String> = self
            .db
            .call(|c| {
                let mut st = c.prepare("SELECT doc FROM ext_modules_installed ORDER BY id")?;
                let rows = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                Ok(rows)
            })
            .await?;
        docs.iter().map(|d| serde_json::from_str(d).map_err(|e| StorageError::Json(e).into())).collect()
    }

    /// Deletes a module row; returns whether it existed.
    ///
    /// # Errors
    /// Storage.
    pub async fn delete(&self, id: &str) -> ModuleResult<bool> {
        let id = id.to_owned();
        let n = self.db.call(move |c| Ok(c.execute("DELETE FROM ext_modules_installed WHERE id = ?1", [id])?)).await?;
        Ok(n > 0)
    }
}
