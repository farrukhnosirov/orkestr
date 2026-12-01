//! Package archives shared by `.orkp` plugins (`orkestr-plugins`) and `.orkm`
//! external modules (`orkestr-module-host`): safe in-memory zip reading,
//! confined extraction, zip writing and the signature check against the
//! [`TrustStore`] (moved out of `orkestr_plugins::package`, Orkestr 2.0 stage 3).
//!
//! Parsing is done fully in memory with the guards of
//! `orkestr-extensions::archive` (zip slip, links, zip bombs): every entry name
//! is normalized and confined (no `..`, absolute paths, drive letters,
//! backslashes, `:` streams, reserved device names, control characters,
//! case-insensitive duplicates), symlinks are refused, and the entry count,
//! per-file size, total size and compression ratio are capped while the
//! **actual** decompressed bytes are counted.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use crate::signing::{self, PackageSignature, SignerInfo, TrustStore};
use crate::PluginError;

/// Manifest file name at the package root.
pub const MANIFEST_FILE: &str = "orkestr-plugin.json";

/// Signature file name at the package root.
pub const SIGNATURE_FILE: &str = "signature.json";

/// Max unpacked size of a package.
pub const MAX_UNPACKED_BYTES: u64 = 64 * 1024 * 1024;

/// Max size of one file.
pub const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// Max package (zip) size.
pub const MAX_PACKAGE_BYTES: usize = 64 * 1024 * 1024;

/// Max entries in a package.
pub const MAX_ENTRIES: usize = 2_048;

/// Max decompressed / compressed ratio for entries over 1 MiB.
pub const MAX_RATIO: u64 = 100;

const S_IFMT: u32 = 0o170_000;

const S_IFLNK: u32 = 0o120_000;

const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Normalizes and confines an archive entry name.
///
/// # Errors
/// Unsafe name.
pub fn normalize_entry(raw: &str) -> Result<String, PluginError> {
    let unsafe_name = |why: &str| PluginError::Package(format!("unsafe entry name `{raw}`: {why}"));
    if raw.is_empty() || raw.len() > 255 {
        return Err(unsafe_name("empty or too long"));
    }
    if raw.contains('\\') || raw.contains(':') || raw.starts_with('/') {
        return Err(unsafe_name("absolute path, drive, stream or backslash"));
    }
    if raw.chars().any(char::is_control) {
        return Err(unsafe_name("control character"));
    }
    let trimmed = raw.trim_end_matches('/');
    let mut parts = Vec::new();
    for c in trimmed.split('/') {
        if c.is_empty() || c == "." || c == ".." {
            return Err(unsafe_name("empty, `.` or `..` component"));
        }
        if c.ends_with('.') || c.ends_with(' ') {
            return Err(unsafe_name("component ends with a dot or space"));
        }
        let stem = c.split('.').next().unwrap_or_default().to_ascii_lowercase();
        if RESERVED.contains(&stem.as_str()) {
            return Err(unsafe_name("reserved device name"));
        }
        parts.push(c);
    }
    Ok(parts.join("/"))
}

/// Reads every file of a zip with the guards above.
///
/// # Errors
/// Not a zip / unsafe / too large.
pub fn read_zip(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, PluginError> {
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(PluginError::Package(format!("package is larger than {MAX_PACKAGE_BYTES} bytes")));
    }
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| PluginError::Package(format!("not a zip: {e}")))?;
    if zip.len() > MAX_ENTRIES {
        return Err(PluginError::Package(format!("{} entries (limit {MAX_ENTRIES})", zip.len())));
    }
    let mut files = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| PluginError::Package(e.to_string()))?;
        let raw = entry.name().to_owned();
        if entry.is_symlink() || entry.unix_mode().is_some_and(|m| m & S_IFMT == S_IFLNK) {
            return Err(PluginError::Package(format!("entry `{raw}` is a symbolic link")));
        }
        let name = normalize_entry(&raw)?;
        if entry.is_dir() || raw.ends_with('/') {
            continue;
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(PluginError::Package(format!("duplicate entry `{raw}`")));
        }
        let declared = entry.size();
        if declared > MAX_FILE_BYTES {
            return Err(PluginError::Package(format!("`{name}` is {declared} bytes (limit {MAX_FILE_BYTES})")));
        }
        let compressed = entry.compressed_size().max(1);
        if declared > (1 << 20) && declared / compressed > MAX_RATIO {
            return Err(PluginError::Package(format!("`{name}` has a suspicious compression ratio (zip bomb?)")));
        }
        let budget = MAX_FILE_BYTES.min(MAX_UNPACKED_BYTES.saturating_sub(total));
        let mut buf = Vec::with_capacity(usize::try_from(declared.min(budget)).unwrap_or(0));
        let n = (&mut entry)
            .take(budget.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| PluginError::Package(format!("`{name}`: {e}")))? as u64;
        if n > budget {
            return Err(PluginError::Package(format!(
                "`{name}` decompresses beyond the size limit (total limit {MAX_UNPACKED_BYTES} bytes)"
            )));
        }
        total += n;
        files.insert(name, buf);
    }
    Ok(files)
}

/// Outcome of [`verify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// Signed by a trusted key.
    Trusted(SignerInfo),
    /// Validly signed by an unknown key (allowed only in dev mode).
    UntrustedDev(SignerInfo),
    /// Unsigned (allowed only in dev mode).
    UnsignedDev,
}

impl Trust {
    /// The signer, if any.
    #[must_use]
    pub fn signer(&self) -> Option<&SignerInfo> {
        match self {
            Trust::Trusted(s) | Trust::UntrustedDev(s) => Some(s),
            Trust::UnsignedDev => None,
        }
    }
}

/// [`verify`] for any package format that uses the same signing scheme
/// (`signature.json` over [`signing::package_message`] of the canonical
/// [`signing::content_digest`]): `.orkp` plugins and `.orkm` modules.
/// `dev_env` names the variable that enables dev mode (for the error text).
///
/// # Errors
/// [`PluginError::Signature`].
pub async fn verify_signature(
    signature: Option<&PackageSignature>,
    content_digest: &str,
    trust: &TrustStore,
    dev: bool,
    dev_env: &str,
) -> Result<Trust, PluginError> {
    let Some(sig) = signature else {
        return if dev {
            Ok(Trust::UnsignedDev)
        } else {
            Err(PluginError::Signature(format!("the package is not signed (unsigned packages need {dev_env}=1)")))
        };
    };
    let message = signing::package_message(content_digest);
    let signer = signing::verify(sig, &message)?;
    match trust.verify_trusted(sig, &message).await {
        Ok(_) => Ok(Trust::Trusted(signer)),
        Err(_) if dev => Ok(Trust::UntrustedDev(signer)),
        Err(e) => Err(e),
    }
}

/// Writes a zip of `entries` (in order, deflated). Used by [`build`], the
/// fixture generator and publishers.
///
/// # Errors
/// Zip writer failure.
pub fn write_zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, PluginError> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        w.start_file(name.as_str(), opts).map_err(|e| PluginError::Internal(e.to_string()))?;
        w.write_all(bytes)?;
    }
    Ok(w.finish().map_err(|e| PluginError::Internal(e.to_string()))?.into_inner())
}

/// Writes already-normalized package files (from [`read_zip`]) under `dest`
/// through a fresh staging folder that replaces `dest` at the end. Every
/// name is re-normalized and confined, and files are created with
/// `create_new` (no overwrite, no following of pre-existing links).
///
/// # Errors
/// Unsafe name / I/O.
pub fn extract_files_to(files: &BTreeMap<String, Vec<u8>>, dest: &Path) -> Result<(), PluginError> {
    let staging = dest.with_extension("staging");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    let result = (|| -> Result<(), PluginError> {
        for (name, bytes) in files {
            let name = &normalize_entry(name)?;
            let target = name.split('/').fold(staging.clone(), |p, c| p.join(c));
            if !target.starts_with(&staging) {
                return Err(PluginError::Package(format!("entry `{name}` escapes the package folder")));
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::OpenOptions::new().write(true).create_new(true).open(&target)?.write_all(bytes)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    std::fs::rename(&staging, dest)?;
    Ok(())
}
