//! The shipped example module stays valid, and packages built by
//! `scripts/modules/pack.mjs` (Node) verify with the Rust implementation.

use orkestr_module_host::package::{self, MANIFEST_FILE};
use orkestr_module_host::ModuleManifest;
use orkestr_plugins::package::Trust;
use orkestr_plugins::TrustStore;

#[test]
fn hello_module_manifest_is_valid() {
    let m = ModuleManifest::from_json(include_bytes!("../../../examples/modules/hello-module/orkestr-module.json"))
        .expect("examples/modules/hello-module/orkestr-module.json");
    assert_eq!(m.id, "orkestr-examples.hello");
    assert!(m.backend.is_some() && m.ui.is_some());
}

/// `ORKESTR_ORKM_FIXTURE=<file.orkm> cargo test -p orkestr-module-host --test example`
/// checks a package produced by `pack.mjs`: zip layout, manifest and an
/// ed25519 signature that verifies once its key is trusted.
#[tokio::test]
async fn packed_module_verifies() {
    let Ok(path) = std::env::var("ORKESTR_ORKM_FIXTURE") else { return };
    let bytes = std::fs::read(&path).expect("read the .orkm fixture");
    let pkg = package::parse(&bytes).expect("parse");
    assert!(pkg.files.contains_key(MANIFEST_FILE));
    let sig = pkg.signature.clone().expect("the fixture is signed");
    let dir = tempfile::tempdir().unwrap();
    let db = orkestr_storage::Db::open(dir.path().join("t.db")).unwrap();
    db.migrate(orkestr_plugins::plugin_migrations()).await.unwrap();
    let trust = TrustStore::new(db);
    assert!(package::verify(&pkg, &trust, false).await.is_err(), "untrusted key refused");
    trust.trust(&sig.public_key, "pack.mjs", "test").await.unwrap();
    assert!(matches!(package::verify(&pkg, &trust, false).await.unwrap(), Trust::Trusted(_)));
}
