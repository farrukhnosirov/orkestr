//! External modules end to end (Orkestr 2.0, stage 4), in module dev mode
//! (`ORKESTR_MODULES_DEV=1`: unsigned packages install; this test binary
//! sets it for its own process only):
//!
//! * the shipped `examples/modules/hello-module`, built by
//!   `scripts/modules/pack.mjs`, installed into a test core with its real
//!   Node.js backend: `modules.invoke greet` answered by the backend, a
//!   `modules.call projects.list` on the module's behalf, the backend's own
//!   `projects.list` with its token, live `ModuleStatusItem` / `ModuleLog`
//!   events (skipped with a message when `node` or the bundler is missing);
//! * a module whose built-in requirement is off at startup is not started,
//!   is listed as `failed` with the reason and starts by itself once the
//!   requirement is enabled;
//! * the emergency stop marks stopped backends (`stopReason`), nothing
//!   restarts them, `modules.start` does.
//!
//! No windows are opened.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures::{SinkExt, StreamExt};
use orkestr_core::{CoreConfig, CoreHandle, ModulesOverride};
use orkestr_module_host::package;
use orkestr_module_host::ModuleManifest;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const HELLO: &str = "orkestr-examples.hello";

/// Module dev mode for this test process (read when a core starts).
fn dev_mode() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var(package::DEV_ENV, "1"));
}

async fn recv(ws: &mut Ws) -> Value {
    loop {
        let msg =
            tokio::time::timeout(Duration::from_secs(30), ws.next()).await.expect("timeout").expect("closed").unwrap();
        match msg {
            Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected message {other:?}"),
        }
    }
}

/// One RPC connection; events that arrive while waiting for a response are kept.
struct Client {
    ws: Ws,
    next: u64,
    events: Vec<Value>,
}

impl Client {
    async fn connect(url: &str, token: &str) -> Self {
        let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        ws.send(Message::Text(json!({"type": "auth", "token": token}).to_string().into())).await.unwrap();
        let res = recv(&mut ws).await;
        assert_eq!(res["ok"], true, "auth: {res}");
        Self { ws, next: 0, events: Vec::new() }
    }

    async fn local(core: &CoreHandle) -> Self {
        Self::connect(&core.url, &core.token).await
    }

    async fn send(&mut self, frame: Value) -> String {
        self.next += 1;
        let id = format!("r{}", self.next);
        let mut frame = frame;
        frame["id"] = Value::String(id.clone());
        self.ws.send(Message::Text(frame.to_string().into())).await.unwrap();
        id
    }

    async fn wait_res(&mut self, id: &str) -> Value {
        loop {
            let v = recv(&mut self.ws).await;
            if v["type"] == "res" && v["id"] == id {
                return v;
            }
            if v["type"] == "event" {
                self.events.push(v["event"].clone());
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(json!({"type": "req", "method": method, "params": params})).await;
        self.wait_res(&id).await
    }

    async fn ok(&mut self, method: &str, params: Value) -> Value {
        let res = self.call(method, params).await;
        assert_eq!(res["ok"], true, "{method}: {res}");
        res["result"].clone()
    }

    async fn subscribe(&mut self, topics: &[&str]) {
        let id = self.send(json!({"type": "sub", "topics": topics})).await;
        assert_eq!(self.wait_res(&id).await["ok"], true);
    }

    /// Waits for an event matching `pred` (kept ones first).
    async fn event_where(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        if let Some(i) = self.events.iter().position(&pred) {
            return self.events.remove(i);
        }
        self.events.clear();
        loop {
            let v = recv(&mut self.ws).await;
            if v["type"] == "event" && pred(&v["event"]) {
                return v["event"].clone();
            }
        }
    }
}

fn find<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list["modules"].as_array().unwrap().iter().find(|m| m["id"] == id)
}

async fn wait_state(c: &mut Client, id: &str, state: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let list = c.ok("modules.list", json!({})).await;
        let m = find(&list, id).cloned().unwrap_or(Value::Null);
        if m["state"] == state {
            return m;
        }
        assert!(Instant::now() < deadline, "{id}: state {} != {state} ({m})", m["state"]);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// `modules.installed` record of `id`.
async fn installed(c: &mut Client, id: &str) -> Value {
    let r = c.ok("modules.installed", json!({})).await;
    r["modules"].as_array().unwrap().iter().find(|m| m["module"]["manifest"]["id"] == id).cloned().unwrap_or_default()
}

fn config(dir: &Path, only: &[&str]) -> CoreConfig {
    CoreConfig {
        modules_override: Some(ModulesOverride::Only(only.iter().map(|s| (*s).to_owned()).collect())),
        ..CoreConfig::for_tests(dir)
    }
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// inspect + install + enable.
async fn install_enabled(c: &mut Client, bytes: &[u8], id: &str) {
    let preview = c.ok("modules.inspect", json!({ "packageBase64": b64(bytes) })).await;
    assert_eq!(preview["trusted"], false, "an unsigned dev package");
    c.ok("modules.install", json!({ "packageBase64": b64(bytes), "acceptedSha256": preview["sha256"] })).await;
    c.ok("modules.setEnabled", json!({ "id": id, "enabled": true })).await;
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn node_version() -> Option<String> {
    let out = std::process::Command::new("node").arg("--version").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Builds the hello example with `scripts/modules/pack.mjs` (unsigned), or
/// `None` (with the reason printed) when Node.js or the bundler is missing.
fn pack_hello(out_dir: &Path) -> Option<Vec<u8>> {
    let Some(version) = node_version() else {
        eprintln!("SKIPPED: `node` is not on PATH — the hello-module end-to-end test needs Node.js");
        return None;
    };
    let root = repo_root();
    if !root.join("node_modules/rolldown").is_dir() {
        eprintln!("SKIPPED: node_modules/rolldown is missing (run `npm install`) — pack.mjs cannot bundle the example");
        return None;
    }
    let out = out_dir.join("hello.orkm");
    let status = std::process::Command::new("node")
        .current_dir(&root)
        .arg("scripts/modules/pack.mjs")
        .arg("examples/modules/hello-module")
        .arg("--unsigned")
        .arg("--out")
        .arg(&out)
        .status()
        .expect("run node scripts/modules/pack.mjs");
    assert!(status.success(), "pack.mjs failed (node {version})");
    Some(std::fs::read(&out).expect("the packed .orkm"))
}

#[tokio::test(flavor = "multi_thread")]
async fn hello_module_runs_with_its_real_node_backend() {
    dev_mode();
    let dir = tempfile::tempdir().unwrap();
    let Some(bytes) = pack_hello(dir.path()) else { return };
    let pkg = package::parse(&bytes).expect("pack.mjs output parses");
    assert!(pkg.signature.is_none(), "--unsigned");
    assert!(pkg.files.contains_key("backend/main.mjs") && pkg.files.contains_key("ui/panel.js"));

    let core = orkestr_core::start(config(dir.path(), &[])).await.unwrap();
    let mut c = Client::local(&core).await;
    let mut events = Client::local(&core).await;
    events.subscribe(&["global"]).await;
    c.ok("projects.create", json!({ "name": "E2E" })).await;
    install_enabled(&mut c, &bytes, HELLO).await;
    wait_state(&mut c, HELLO, "running").await;

    // The UI channel: modules.invoke → ModuleInvoke → the Node backend → modules.respond.
    // The backend connects asynchronously after its process starts: retry while not connected.
    let deadline = Instant::now() + Duration::from_secs(60);
    let reply = loop {
        let res = c
            .call("modules.invoke", json!({ "moduleId": HELLO, "method": "greet", "params": { "name": "Ada" } }))
            .await;
        if res["ok"] == true {
            break res["result"]["result"].clone();
        }
        let logs = c.ok("modules.logs", json!({ "id": HELLO })).await;
        assert!(
            res["error"]["data"]["reason"] == "not_connected" && Instant::now() < deadline,
            "greet failed: {res}; backend log: {logs}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(reply["text"], "Hello, Ada!", "{reply}");
    assert_eq!(reply["greetings"], 1);

    // The backend updated its status bar item; only the app sees it.
    let ev = events.event_where(|e| e["kind"] == "ModuleStatusItem").await;
    assert_eq!(ev["payload"]["moduleId"], HELLO);
    assert_eq!(ev["payload"]["id"], "hello");
    assert_eq!(ev["payload"]["text"], json!({ "en": "Hello ×1", "ru": "Привет ×1" }));

    // A backend handler that uses the module token (`projects.list` is granted).
    let stats = c.ok("modules.invoke", json!({ "moduleId": HELLO, "method": "stats", "params": {} })).await;
    assert_eq!(stats["result"]["projects"], 1, "{stats}");
    // The module UI's core call on the module's behalf.
    let r = c.ok("modules.call", json!({ "moduleId": HELLO, "method": "projects.list", "params": {} })).await;
    assert_eq!(r["result"]["projects"][0]["name"], "E2E", "{r}");
    let e = c.call("modules.call", json!({ "moduleId": HELLO, "method": "tasks.list", "params": {} })).await;
    assert_eq!(e["error"]["code"], "forbidden", "not granted: {e}");

    // modules.log from the backend reaches the app live (batched ModuleLog).
    c.ok("modules.invoke", json!({ "moduleId": HELLO, "method": "command:greet", "params": {} })).await;
    let ev = events
        .event_where(|e| {
            e["kind"] == "ModuleLog"
                && e["payload"]["lines"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|x| x["line"] == "greeting #2 from a command"))
        })
        .await;
    assert_eq!(ev["payload"]["moduleId"], HELLO);

    c.ok("modules.uninstall", json!({ "id": HELLO })).await;
    core.shutdown().await;
}

#[cfg(windows)]
fn serve_script() -> (Value, &'static str, Vec<u8>) {
    (
        json!({ "command": "backend/run.cmd", "args": [] }),
        "backend/run.cmd",
        b"@echo off\r\necho up\r\nping -n 120 127.0.0.1 >NUL\r\n".to_vec(),
    )
}
#[cfg(not(windows))]
fn serve_script() -> (Value, &'static str, Vec<u8>) {
    (json!({ "command": "sh", "args": ["backend/run.sh"] }), "backend/run.sh", b"echo up\nsleep 120\n".to_vec())
}

/// An unsigned package with a long-running script backend requiring `requires`.
fn script_module(id: &str, requires: &[&str]) -> Vec<u8> {
    let (backend, path, script) = serve_script();
    let m: ModuleManifest = serde_json::from_value(json!({
        "id": id, "name": "Waiter", "version": "1.0.0", "publisher": "Acme", "abi": 1,
        "backend": backend,
        "permissions": [{ "capability": "backend", "reason": "Runs a script" }],
        "requires": requires,
    }))
    .unwrap();
    let files = BTreeMap::from([(path.to_owned(), script)]);
    package::build(&m, &files, None).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_for_a_builtin_module_and_emergency_stop() {
    dev_mode();
    let dir = tempfile::tempdir().unwrap();
    let id = "acme.waiter";
    {
        let core = orkestr_core::start(config(dir.path(), &["dashboards"])).await.unwrap();
        let mut c = Client::local(&core).await;
        install_enabled(&mut c, &script_module(id, &["dashboards"]), id).await;
        wait_state(&mut c, id, "running").await;
        core.shutdown().await;
    }

    // Restart with the requirement off: enabled, not started, the reason is listed.
    let core = orkestr_core::start(config(dir.path(), &[])).await.unwrap();
    let mut c = Client::local(&core).await;
    let m = wait_state(&mut c, id, "failed").await;
    assert_eq!(m["enabled"], true);
    assert!(m["error"].as_str().is_some_and(|e| e.contains("dashboards")), "{m}");
    assert_eq!(installed(&mut c, id).await["state"], "stopped", "the backend was not started");
    let e = c.call("modules.start", json!({ "id": id })).await;
    assert_eq!(e["error"]["code"], "conflict", "{e}");

    // Enabling the built-in module starts the waiting module by itself.
    let r = c.ok("modules.setEnabled", json!({ "id": "dashboards", "enabled": true })).await;
    assert_eq!(find(&r, "dashboards").unwrap()["requiredBy"], json!([id]));
    wait_state(&mut c, id, "running").await;

    // Emergency stop: stopped with a reason, nothing restarts it, not even enabling a requirement.
    c.ok("emergency.stopAll", json!({})).await;
    let m = wait_state(&mut c, id, "stopped").await;
    assert_eq!(m["error"], "stopped by the emergency stop", "{m}");
    assert_eq!(installed(&mut c, id).await["stopReason"], "emergencyStop");
    c.ok("emergency.reset", json!({})).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(installed(&mut c, id).await["state"], "stopped");

    // The user starts it again: the reason is gone.
    c.ok("modules.start", json!({ "id": id })).await;
    wait_state(&mut c, id, "running").await;
    assert!(installed(&mut c, id).await.get("stopReason").is_none());
    core.shutdown().await;
}
