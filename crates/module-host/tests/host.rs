//! `ModuleHost` end to end: inspect / install / enable / quarantine / token /
//! stop / disable / uninstall with script backends (`cmd` / `sh`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orkestr_module_host::package::{self, MANIFEST_FILE};
use orkestr_module_host::supervisor::RestartPolicy;
use orkestr_module_host::{
    BackendState, ModuleError, ModuleEventSink, ModuleHost, ModuleHostConfig, ModuleHostEvent, ModuleHostService,
    ModuleManifest, StopReason,
};
use orkestr_trust::{PublisherKeyPair, TrustStore};
use parking_lot::Mutex;

#[derive(Default)]
struct Sink(Mutex<Vec<ModuleHostEvent>>);

impl ModuleEventSink for Sink {
    fn emit(&self, event: ModuleHostEvent) {
        self.0.lock().push(event);
    }
}

#[cfg(windows)]
fn script(body: &str) -> (serde_json::Value, String, Vec<u8>) {
    (
        serde_json::json!({ "command": "backend/run.cmd", "args": [] }),
        "backend/run.cmd".into(),
        format!("@echo off\r\n{body}\r\n").into_bytes(),
    )
}
#[cfg(not(windows))]
fn script(body: &str) -> (serde_json::Value, String, Vec<u8>) {
    (
        serde_json::json!({ "command": "sh", "args": ["backend/run.sh"] }),
        "backend/run.sh".into(),
        format!("{body}\n").into_bytes(),
    )
}

#[cfg(windows)]
const CRASH: &str = "exit /b 3";
#[cfg(not(windows))]
const CRASH: &str = "exit 3";
#[cfg(windows)]
const SERVE: &str = "echo token=%ORKESTR_MODULE_TOKEN% id=%ORKESTR_MODULE_ID%\r\nping -n 60 127.0.0.1 >NUL";
#[cfg(not(windows))]
const SERVE: &str = "echo token=$ORKESTR_MODULE_TOKEN id=$ORKESTR_MODULE_ID\nsleep 60";

fn module(id: &str, version: &str, body: Option<&str>) -> (ModuleManifest, BTreeMap<String, Vec<u8>>) {
    let mut files = BTreeMap::from([("ui/index.html".to_owned(), b"<!doctype html><p>hi</p>".to_vec())]);
    let mut m = serde_json::json!({
        "id": id, "name": "Test", "version": version, "publisher": "Acme", "abi": 1,
        "ui": { "entry": "index.html" },
        "permissions": [{ "capability": "rpcRead", "scope": "projects.list", "reason": "Lists projects" }],
        "contributes": { "panels": [{ "id": "main", "title": "Test" }] }
    });
    if let Some(body) = body {
        let (backend, path, bytes) = script(body);
        m["backend"] = backend;
        m["permissions"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "capability": "backend", "reason": "Runs a script" }));
        files.insert(path, bytes);
    }
    (serde_json::from_value(m).unwrap(), files)
}

async fn host(dev: bool) -> (tempfile::TempDir, ModuleHost, Arc<Sink>, TrustStore) {
    let dir = tempfile::tempdir().unwrap();
    let db = orkestr_storage::Db::open(dir.path().join("t.db")).unwrap();
    // One migration list (the migrator refuses rows it does not know).
    let mut all = orkestr_trust::migrations();
    all.extend(orkestr_module_host::module_host_migrations());
    db.migrate(all).await.unwrap();
    let trust = TrustStore::new(db.clone());
    let mut cfg = ModuleHostConfig::new(dir.path().join("modules"), semver::Version::new(2, 0, 0));
    cfg.dev = dev;
    cfg.restart = RestartPolicy {
        max_failures: 3,
        base_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(100),
        stable_after: Duration::from_secs(60),
    };
    let sink = Arc::new(Sink::default());
    let host = ModuleHost::new(cfg, db, trust.clone(), Arc::clone(&sink) as Arc<dyn ModuleEventSink>);
    host.set_core_url("ws://127.0.0.1:1/rpc");
    (dir, host, sink, trust)
}

async fn install(host: &ModuleHost, bytes: Vec<u8>) -> orkestr_module_host::ExternalModuleStatus {
    let preview = host.inspect(bytes.clone()).await.unwrap();
    host.install(bytes, &preview.sha256).await.unwrap()
}

async fn wait_state(host: &ModuleHost, id: &str, want: BackendState) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let s = host.get(id).await.unwrap();
        if s.state == want {
            return;
        }
        assert!(Instant::now() < deadline, "state {:?} != {want:?} ({:?})", s.state, s.error);
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn signed_install_requires_trust_and_the_accepted_package() {
    let (_dir, host, sink, trust) = host(false).await;
    let key = PublisherKeyPair::generate();
    let (m, files) = module("acme.ui", "1.0.0", None);
    let bytes = package::build(&m, &files, Some(&key)).unwrap();
    // Untrusted publisher outside dev mode.
    assert!(matches!(host.inspect(bytes.clone()).await, Err(ModuleError::Signature(_))));
    trust.trust(&key.public_key_b64(), "Acme", "test").await.unwrap();
    let preview = host.inspect(bytes.clone()).await.unwrap();
    assert!(preview.trusted && preview.installed_version.is_none());
    assert_eq!(preview.signer_key_id.as_deref(), Some(key.key_id().as_str()));
    // The user accepted another package's permissions.
    assert!(matches!(host.install(bytes.clone(), "00").await, Err(ModuleError::Conflict(_))));
    let st = host.install(bytes, &preview.sha256).await.unwrap();
    assert!(!st.module.enabled && st.module.trusted && st.state == BackendState::None);
    assert!(host.config().modules_dir.join("acme.ui/pkg/ui/index.html").is_file());
    // Unsigned packages are refused outside dev mode.
    let unsigned = package::build(&m, &files, None).unwrap();
    assert!(matches!(host.inspect(unsigned).await, Err(ModuleError::Signature(_))));
    // Downgrade refused, enable a UI-only module.
    let (old, old_files) = module("acme.ui", "0.9.0", None);
    let older = package::build(&old, &old_files, Some(&key)).unwrap();
    assert!(matches!(host.inspect(older).await, Err(ModuleError::Conflict(_))));
    let st = host.enable("acme.ui").await.unwrap();
    assert!(st.module.enabled && st.state == BackendState::None);
    host.uninstall("acme.ui").await.unwrap();
    assert!(!host.config().modules_dir.join("acme.ui").exists());
    assert!(host.list().await.unwrap().is_empty());
    let events = sink.0.lock();
    assert!(events.iter().any(|e| matches!(e, ModuleHostEvent::Installed { id, .. } if id == "acme.ui")));
    assert!(events.iter().any(|e| matches!(e, ModuleHostEvent::Uninstalled { id } if id == "acme.ui")));
}

#[tokio::test]
async fn crashing_backend_is_quarantined_until_enabled_again() {
    let (_dir, host, sink, _trust) = host(true).await;
    let (m, files) = module("acme.crash", "1.0.0", Some(CRASH));
    install(&host, package::build(&m, &files, None).unwrap()).await;
    host.enable("acme.crash").await.unwrap();
    wait_state(&host, "acme.crash", BackendState::Quarantined).await;
    let st = host.get("acme.crash").await.unwrap();
    assert!(st.module.quarantined.as_deref().is_some_and(|r| r.contains("3 consecutive")), "{st:?}");
    assert!(sink.0.lock().iter().any(|e| matches!(e, ModuleHostEvent::Quarantined { id, .. } if id == "acme.crash")));
    // Quarantine survives a restart of the host (persisted) and blocks `start`.
    assert!(matches!(host.start("acme.crash").await, Err(ModuleError::Denied(_))));
    assert!(host.list().await.unwrap()[0].module.quarantined.is_some());
    // Enabling again clears it (and the backend crashes again).
    let st = host.enable("acme.crash").await.unwrap();
    assert!(st.module.quarantined.is_none());
    host.disable("acme.crash").await.unwrap();
    assert_eq!(host.get("acme.crash").await.unwrap().state, BackendState::Stopped);
}

#[tokio::test]
async fn running_backend_gets_a_scoped_token_revoked_on_stop() {
    let (_dir, host, _sink, _trust) = host(true).await;
    let (m, files) = module("acme.serve", "1.0.0", Some(SERVE));
    install(&host, package::build(&m, &files, None).unwrap()).await;
    // Package layout and manifest on disk.
    assert!(host.config().modules_dir.join("acme.serve/pkg").join(MANIFEST_FILE).is_file());
    host.enable("acme.serve").await.unwrap();
    wait_state(&host, "acme.serve", BackendState::Running).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    let line = loop {
        if let Some((_, l)) = host.logs("acme.serve").into_iter().find(|(_, l)| l.starts_with("token=")) {
            break l;
        }
        assert!(Instant::now() < deadline, "no token line: {:?}", host.logs("acme.serve"));
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    let token = line.trim_start_matches("token=").split_whitespace().next().unwrap().to_owned();
    assert!(line.contains("id=acme.serve"), "{line}");
    let grant = host.tokens().authorize(&token, "projects.list").unwrap();
    assert_eq!(grant.module_id, "acme.serve");
    assert!(host.tokens().authorize(&token, "projects.get").is_err());
    assert!(host.tokens().authorize(&token, "secrets.list").is_err());
    let pid = host.get("acme.serve").await.unwrap().pid.unwrap();
    host.stop("acme.serve").await.unwrap();
    assert!(host.tokens().authorize(&token, "projects.list").is_err(), "token revoked on stop");
    assert_eq!(host.get("acme.serve").await.unwrap().state, BackendState::Stopped);
    use orkestr_platform::ProcessControl as _;
    let deadline = Instant::now() + Duration::from_secs(10);
    while orkestr_platform::NativeProcessControl.is_alive(pid) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!orkestr_platform::NativeProcessControl.is_alive(pid));
    // Update while enabled restarts it; uninstall stops it and removes data.
    let (m2, files2) = module("acme.serve", "1.1.0", Some(SERVE));
    let st = install(&host, package::build(&m2, &files2, None).unwrap()).await;
    assert!(st.module.enabled && st.module.manifest.version == "1.1.0");
    wait_state(&host, "acme.serve", BackendState::Running).await;
    host.uninstall("acme.serve").await.unwrap();
    assert!(!host.config().modules_dir.join("acme.serve").exists());
    host.shutdown().await;
}

#[tokio::test]
async fn emergency_stop_records_a_reason_until_the_next_start_or_stop() {
    let (_dir, host, _sink, _trust) = host(true).await;
    let (m, files) = module("acme.halt", "1.0.0", Some(SERVE));
    install(&host, package::build(&m, &files, None).unwrap()).await;
    host.enable("acme.halt").await.unwrap();
    wait_state(&host, "acme.halt", BackendState::Running).await;

    let stopped = host.stop_all(Some(StopReason::EmergencyStop)).await;
    assert_eq!(stopped, vec!["acme.halt".to_owned()]);
    let s = host.get("acme.halt").await.unwrap();
    assert_eq!((s.state, s.stop_reason), (BackendState::Stopped, Some(StopReason::EmergencyStop)));
    assert!(s.module.enabled, "the module stays enabled");
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["stopReason"], "emergencyStop");
    // Nothing was running: nothing to report, the reason stays.
    assert!(host.stop_all(Some(StopReason::EmergencyStop)).await.is_empty());

    // The user's start clears it; a user stop too.
    host.start("acme.halt").await.unwrap();
    wait_state(&host, "acme.halt", BackendState::Running).await;
    assert_eq!(host.get("acme.halt").await.unwrap().stop_reason, None);
    host.stop_all(Some(StopReason::EmergencyStop)).await;
    host.stop("acme.halt").await.unwrap();
    assert_eq!(host.get("acme.halt").await.unwrap().stop_reason, None);
    // A disabled module shows no reason.
    host.start("acme.halt").await.unwrap();
    host.stop_all(Some(StopReason::EmergencyStop)).await;
    host.disable("acme.halt").await.unwrap();
    assert_eq!(host.get("acme.halt").await.unwrap().stop_reason, None);
    host.shutdown().await;
}
