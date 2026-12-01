//! `.orkm` packages: zip with `orkestr-module.json`, `signature.json` and
//! payload files (`ui/*`, `backend/*`, ...).
//!
//! The container format, the unpacking guards (zip slip, links, devices,
//! duplicates, zip bombs) and the signature scheme are those of `.orkp`
//! plugin packages (`orkestr_plugins::package` / `signing`): one trust chain
//! ([`orkestr_plugins::TrustStore`]) for plugins, marketplace and modules.

use std::collections::BTreeMap;
use std::path::Path;

use orkestr_plugins::package::{self as pkgfmt, Trust};
use orkestr_plugins::signing::{self, PackageSignature, PublisherKeyPair};
use orkestr_plugins::TrustStore;

use crate::error::{ModuleError, ModuleResult};
use crate::manifest::{self, ModuleManifest};

/// Manifest file name at the package root.
pub const MANIFEST_FILE: &str = "orkestr-module.json";
/// Signature file name at the package root (same as `.orkp`).
pub const SIGNATURE_FILE: &str = pkgfmt::SIGNATURE_FILE;
/// Package file extension.
pub const EXTENSION: &str = "orkm";
/// Env var enabling unsigned / untrusted module packages (development only).
pub const DEV_ENV: &str = "ORKESTR_MODULES_DEV";

/// A parsed, not yet trusted module package.
#[derive(Debug, Clone)]
pub struct ModulePackage {
    /// Validated manifest.
    pub manifest: ModuleManifest,
    /// sha256 of the package bytes (hex).
    pub sha256: String,
    /// Canonical content digest (what the signature covers).
    pub content_digest: String,
    /// Signature, if any.
    pub signature: Option<PackageSignature>,
    /// Every file (normalized path → bytes), manifest and signature included.
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Whether module dev mode (unsigned / untrusted packages) is on.
#[must_use]
pub fn dev_mode() -> bool {
    std::env::var(DEV_ENV).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"))
}

/// Parses a package (structure + manifest; no signature decision).
///
/// # Errors
/// Invalid zip / unsafe entries / invalid manifest.
pub fn parse(bytes: &[u8]) -> ModuleResult<ModulePackage> {
    let files = pkgfmt::read_zip(bytes)?;
    if files.contains_key(pkgfmt::MANIFEST_FILE) {
        return Err(ModuleError::Package(format!(
            "`{}` found: this is a plugin package (.orkp), not a module",
            pkgfmt::MANIFEST_FILE
        )));
    }
    let raw = files.get(MANIFEST_FILE).ok_or_else(|| ModuleError::Package(format!("`{MANIFEST_FILE}` is missing")))?;
    let manifest: ModuleManifest =
        serde_json::from_slice(raw).map_err(|e| ModuleError::Package(format!("invalid manifest: {e}")))?;
    manifest::validate(&manifest, Some(&files))?;
    let signature = files
        .get(SIGNATURE_FILE)
        .map(|s| serde_json::from_slice::<PackageSignature>(s))
        .transpose()
        .map_err(|e| ModuleError::Signature(format!("invalid {SIGNATURE_FILE}: {e}")))?;
    Ok(ModulePackage {
        manifest,
        sha256: signing::sha256_hex(bytes),
        content_digest: signing::content_digest(&files),
        signature,
        files,
    })
}

/// Verifies the signature against the trust store. A signature that does not
/// match the content is **always** refused; unsigned or untrusted packages
/// pass only when `dev` is true.
///
/// # Errors
/// [`ModuleError::Signature`].
pub async fn verify(pkg: &ModulePackage, trust: &TrustStore, dev: bool) -> ModuleResult<Trust> {
    Ok(pkgfmt::verify_signature(pkg.signature.as_ref(), &pkg.content_digest, trust, dev, DEV_ENV).await?)
}

/// Builds a `.orkm`: `manifest` + payload `files`, signed with `key` when given.
///
/// # Errors
/// Invalid manifest / payload.
pub fn build(
    manifest: &ModuleManifest,
    files: &BTreeMap<String, Vec<u8>>,
    key: Option<&PublisherKeyPair>,
) -> ModuleResult<Vec<u8>> {
    let mut all: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (k, v) in files {
        let n = pkgfmt::normalize_entry(k)?;
        if n == MANIFEST_FILE || n == SIGNATURE_FILE {
            continue;
        }
        all.insert(n, v.clone());
    }
    all.insert(
        MANIFEST_FILE.to_owned(),
        serde_json::to_vec_pretty(manifest).map_err(|e| ModuleError::Internal(e.to_string()))?,
    );
    manifest::validate(manifest, Some(&all))?;
    if let Some(k) = key {
        let sig = k.sign(&signing::package_message(&signing::content_digest(&all)));
        all.insert(
            SIGNATURE_FILE.to_owned(),
            serde_json::to_vec_pretty(&sig).map_err(|e| ModuleError::Internal(e.to_string()))?,
        );
    }
    Ok(pkgfmt::write_zip(&all.into_iter().collect::<Vec<_>>())?)
}

/// Writes the package files under `dest` (staged, then swapped in).
///
/// # Errors
/// I/O / unsafe names.
pub fn extract_to(pkg: &ModulePackage, dest: &Path) -> ModuleResult<()> {
    Ok(pkgfmt::extract_files_to(&pkg.files, dest)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::sample;

    pub(crate) fn payload() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            ("ui/index.html".to_owned(), b"<!doctype html><p>hi</p>".to_vec()),
            ("ui/settings.html".to_owned(), b"<!doctype html><p>settings</p>".to_vec()),
            ("backend/main.mjs".to_owned(), b"console.log('hi')".to_vec()),
        ])
    }

    async fn trust() -> (tempfile::TempDir, TrustStore) {
        let dir = tempfile::tempdir().unwrap();
        let db = orkestr_storage::Db::open(dir.path().join("t.db")).unwrap();
        db.migrate(orkestr_plugins::plugin_migrations()).await.unwrap();
        (dir, TrustStore::new(db))
    }

    #[test]
    fn path_attacks_are_rejected() {
        for evil in ["../evil.txt", "ui/../../evil.txt", "/abs.txt", "C:/x.txt", "ui\\x.html", "con.txt", "a:stream"] {
            let z = pkgfmt::write_zip(&[
                (MANIFEST_FILE.into(), serde_json::to_vec(&sample()).unwrap()),
                (evil.into(), b"x".to_vec()),
            ])
            .unwrap();
            assert!(matches!(parse(&z), Err(ModuleError::Package(m)) if m.contains("unsafe")), "{evil}");
        }
        // Case-insensitive duplicates.
        let z = pkgfmt::write_zip(&[("ui/index.html".into(), b"a".to_vec()), ("UI/INDEX.html".into(), b"b".to_vec())])
            .unwrap();
        assert!(parse(&z).is_err());
        // Plugin packages are not modules.
        let z = pkgfmt::write_zip(&[(pkgfmt::MANIFEST_FILE.into(), b"{}".to_vec())]).unwrap();
        assert!(matches!(parse(&z), Err(ModuleError::Package(m)) if m.contains("plugin package")));
        // Missing referenced file.
        let mut files = payload();
        files.remove("ui/settings.html");
        assert!(build(&sample(), &files, None).is_err());
    }

    #[tokio::test]
    async fn signatures_tamper_foreign_key_and_dev_mode() {
        let (_dir, trust) = trust().await;
        let key = PublisherKeyPair::generate();
        trust.trust(&key.public_key_b64(), "Acme", "test").await.unwrap();
        let bytes = build(&sample(), &payload(), Some(&key)).unwrap();
        let pkg = parse(&bytes).unwrap();
        assert!(matches!(verify(&pkg, &trust, false).await.unwrap(), Trust::Trusted(_)));

        // Tampered payload, original signature: always refused.
        let mut files = pkgfmt::read_zip(&bytes).unwrap();
        files.insert("ui/index.html".into(), b"<script>steal()</script>".to_vec());
        let tampered = parse(&pkgfmt::write_zip(&files.into_iter().collect::<Vec<_>>()).unwrap()).unwrap();
        assert!(matches!(verify(&tampered, &trust, false).await, Err(ModuleError::Signature(_))));
        assert!(matches!(verify(&tampered, &trust, true).await, Err(ModuleError::Signature(_))));

        // Signature swapped for one by another key over the same content: untrusted.
        let other = PublisherKeyPair::generate();
        let foreign = parse(&build(&sample(), &payload(), Some(&other)).unwrap()).unwrap();
        assert!(
            matches!(verify(&foreign, &trust, false).await, Err(ModuleError::Signature(m)) if m.contains("not trusted"))
        );
        assert!(matches!(verify(&foreign, &trust, true).await.unwrap(), Trust::UntrustedDev(_)));

        // Forged signature: trusted key id/public key, but signature bytes from another key.
        let mut forged_files = pkgfmt::read_zip(&bytes).unwrap();
        let mut sig: PackageSignature = serde_json::from_slice(&forged_files[SIGNATURE_FILE]).unwrap();
        sig.signature = other.sign(&signing::package_message(&pkg.content_digest)).signature;
        forged_files.insert(SIGNATURE_FILE.into(), serde_json::to_vec(&sig).unwrap());
        let forged = parse(&pkgfmt::write_zip(&forged_files.into_iter().collect::<Vec<_>>()).unwrap()).unwrap();
        assert!(matches!(verify(&forged, &trust, true).await, Err(ModuleError::Signature(_))));

        // Unsigned: dev mode only.
        let unsigned = parse(&build(&sample(), &payload(), None).unwrap()).unwrap();
        assert!(verify(&unsigned, &trust, false).await.is_err());
        assert_eq!(verify(&unsigned, &trust, true).await.unwrap(), Trust::UnsignedDev);

        // Extraction keeps the layout.
        let out = tempfile::tempdir().unwrap();
        let dest = out.path().join("pkg");
        extract_to(&pkg, &dest).unwrap();
        assert!(dest.join("ui").join("index.html").is_file() && dest.join(MANIFEST_FILE).is_file());
    }
}
