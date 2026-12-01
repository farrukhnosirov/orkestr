//! External modules over a real WebSocket (Orkestr 2.0, stage 4): the
//! `hello-module` example package, inspect / install / enable / start with a
//! script backend started by the core, module token connections (granted,
//! refused and local-only methods, `events.replay`, event filtering), the
//! `modules.invoke` → `ModuleInvoke` → `modules.respond` round trip and its
//! timeout, `modules.call`, quarantine in `modules.list`, `requires` on
//! built-in modules, emergency stop and uninstall.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures::{SinkExt, StreamExt};
use orkestr_core::{CoreConfig, CoreHandle, ModulesOverride};
use orkestr_module_host::package;
use orkestr_module_host::ModuleManifest;
use orkestr_protocol::event::{EventKind, LogLevel, LogPayload};
use orkestr_protocol::methods::modules::ModuleInvokePayload;
use orkestr_protocol::NewEvent;
use orkestr_trust::PublisherKeyPair;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn recv(ws: &mut Ws) -> Value {
    loop {
        let msg =
            tokio::time::timeout(Duration::from_secs(20), ws.next()).await.expect("timeout").expect("closed").unwrap();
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
    async fn connect(url: &str, token: &str) -> Result<Self, Value> {
        let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        ws.send(Message::Text(json!({"type": "auth", "token": token}).to_string().into())).await.unwrap();
        let res = recv(&mut ws).await;
        if res["ok"] == true {
            Ok(Self { ws, next: 0, events: Vec::new() })
        } else {
            Err(res)
        }
    }

    async fn local(core: &CoreHandle) -> Self {
        Self::connect(&core.url, &core.token).await.expect("core token")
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

    async fn err(&mut self, method: &str, params: Value) -> Value {
        let res = self.call(method, params).await;
        assert_eq!(res["ok"], false, "{method} should fail: {res}");
        res["error"].clone()
    }

    async fn subscribe(&mut self, topics: &[&str]) {
        let id = self.send(json!({"type": "sub", "topics": topics})).await;
        assert_eq!(self.wait_res(&id).await["ok"], true);
    }

    /// Next event (kept ones first).
    async fn event(&mut self) -> Value {
        if !self.events.is_empty() {
            return self.events.remove(0);
        }
        loop {
            let v = recv(&mut self.ws).await;
            if v["type"] == "event" {
                return v["event"].clone();
            }
        }
    }

    /// Waits for an event matching `pred`, returning the skipped kinds too.
    async fn event_where(&mut self, pred: impl Fn(&Value) -> bool) -> (Value, Vec<String>) {
        let mut skipped = Vec::new();
        loop {
            let ev = self.event().await;
            if pred(&ev) {
                return (ev, skipped);
            }
            skipped.push(ev["kind"].as_str().unwrap_or_default().to_owned());
        }
    }
}

#[cfg(windows)]
fn script(body: &str) -> (Value, String, Vec<u8>) {
    (
        json!({ "command": "backend/run.cmd", "args": [] }),
        "backend/run.cmd".into(),
        format!("@echo off\r\n{body}\r\n").into_bytes(),
    )
}
#[cfg(not(windows))]
fn script(body: &str) -> (Value, String, Vec<u8>) {
    (json!({ "command": "sh", "args": ["backend/run.sh"] }), "backend/run.sh".into(), format!("{body}\n").into_bytes())
}

/// Prints its environment, then stays up (a stand-in for a real backend; the
/// test connects with the printed token as that backend).
#[cfg(windows)]
const SERVE: &str = "echo token=%ORKESTR_MODULE_TOKEN%\r\necho url=%ORKESTR_MODULE_URL%\r\nping -n 120 127.0.0.1 >NUL";
#[cfg(not(windows))]
const SERVE: &str = "echo token=$ORKESTR_MODULE_TOKEN\necho url=$ORKESTR_MODULE_URL\nsleep 120";
#[cfg(windows)]
const CRASH: &str = "exit /b 3";
#[cfg(not(windows))]
const CRASH: &str = "exit 3";

fn module(id: &str, backend: Option<&str>, requires: &[&str]) -> (ModuleManifest, BTreeMap<String, Vec<u8>>) {
    let mut files = BTreeMap::from([("ui/index.html".to_owned(), b"<!doctype html><p>hi</p>".to_vec())]);
    let mut m = json!({
        "id": id, "name": "Echo", "version": "1.0.0", "publisher": "Acme", "abi": 1,
        "description": "Test module",
        "ui": { "entry": "index.html" },
        "permissions": [
            { "capability": "rpcRead", "scope": "projects.list", "reason": "Lists projects" },
            { "capability": "events", "scope": "ModulesChanged", "reason": "Module list" }
        ],
        "contributes": { "panels": [{ "id": "main", "title": "Echo" }] },
        "requires": requires,
    });
    if let Some(body) = backend {
        let (b, path, bytes) = script(body);
        m["backend"] = b;
        m["permissions"].as_array_mut().unwrap().push(json!({ "capability": "backend", "reason": "Runs a script" }));
        files.insert(path, bytes);
    }
    (serde_json::from_value(m).unwrap(), files)
}

async fn trusted_key(core: &CoreHandle) -> PublisherKeyPair {
    let key = PublisherKeyPair::generate();
    orkestr_trust::TrustStore::new(core.services.db.clone())
        .trust(&key.public_key_b64(), "Acme", "test")
        .await
        .unwrap();
    key
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// inspect + install (the accepted sha256 of the preview).
async fn install(c: &mut Client, bytes: &[u8]) -> Value {
    let preview = c.ok("modules.inspect", json!({ "packageBase64": b64(bytes) })).await;
    c.ok("modules.install", json!({ "packageBase64": b64(bytes), "acceptedSha256": preview["sha256"] })).await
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

/// `(token, url)` printed by the SERVE backend (read through `modules.logs`).
async fn backend_env(c: &mut Client, id: &str, not: Option<&str>) -> (String, String) {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let logs = c.ok("modules.logs", json!({ "id": id })).await;
        let lines: Vec<String> =
            logs["lines"].as_array().unwrap().iter().map(|l| l["line"].as_str().unwrap().trim().to_owned()).collect();
        let token = lines.iter().rev().find_map(|l| l.strip_prefix("token=")).filter(|t| Some(*t) != not);
        let url = lines.iter().rev().find_map(|l| l.strip_prefix("url="));
        if let (Some(t), Some(u)) = (token, url) {
            return (t.to_owned(), u.to_owned());
        }
        assert!(Instant::now() < deadline, "no backend env in the logs: {lines:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn config(dir: &std::path::Path, only: &[&str]) -> CoreConfig {
    CoreConfig {
        modules_override: Some(ModulesOverride::Only(only.iter().map(|s| (*s).to_owned()).collect())),
        ..CoreConfig::for_tests(dir)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hello_module_package_inspects_installs_and_uninstalls() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start(config(dir.path(), &["plugins"])).await.unwrap();
    // `ORKESTR_ORKM_FIXTURE=<hello .orkm from scripts/modules/pack.mjs>` checks the
    // Node-built package; otherwise the same files are packed here.
    let bytes = if let Ok(path) = std::env::var("ORKESTR_ORKM_FIXTURE") {
        let bytes = std::fs::read(&path).expect("read the .orkm fixture");
        let sig = package::parse(&bytes).unwrap().signature.expect("the fixture is signed");
        orkestr_trust::TrustStore::new(core.services.db.clone())
            .trust(&sig.public_key, "pack.mjs", "test")
            .await
            .unwrap();
        bytes
    } else {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/modules/hello-module");
        let manifest = ModuleManifest::from_json(&std::fs::read(root.join("orkestr-module.json")).unwrap()).unwrap();
        let mut files = BTreeMap::new();
        for f in ["index.html", "settings.html", "style.css"] {
            files.insert(format!("ui/{f}"), std::fs::read(root.join("ui").join(f)).unwrap());
        }
        files.insert("backend/main.mjs".to_owned(), std::fs::read(root.join("src/backend.mjs")).unwrap());
        let key = trusted_key(&core).await;
        package::build(&manifest, &files, Some(&key)).unwrap()
    };
    let pkg_path = dir.path().join("hello.orkm");
    std::fs::write(&pkg_path, &bytes).unwrap();
    let mut c = Client::local(&core).await;

    let preview = c.ok("modules.inspect", json!({ "path": pkg_path.display().to_string() })).await;
    assert_eq!(preview["manifest"]["id"], "orkestr-examples.hello");
    assert_eq!(preview["trusted"], true);
    assert!(preview["signerFingerprint"].as_str().is_some_and(|f| !f.is_empty()));
    assert_eq!(preview["manifest"]["permissions"].as_array().unwrap().len(), 4);
    assert!(preview.get("installedVersion").is_none());
    let sha = preview["sha256"].as_str().unwrap().to_owned();
    // exactly the inspected package, and exactly one source
    let e = c.err("modules.install", json!({ "path": pkg_path.display().to_string(), "acceptedSha256": "00" })).await;
    assert_eq!(e["code"], "conflict");
    let e = c.err("modules.inspect", json!({})).await;
    assert_eq!(e["code"], "bad_request");

    let r = c.ok("modules.install", json!({ "path": pkg_path.display().to_string(), "acceptedSha256": sha })).await;
    assert_eq!(r["module"]["kind"], "external");
    assert_eq!(r["module"]["enabled"], false);
    assert_eq!(r["module"]["state"], "disabled");
    assert_eq!(r["module"]["name"], "Hello Module");
    assert_eq!(r["status"]["module"]["manifest"]["id"], "orkestr-examples.hello");
    let list = c.ok("modules.list", json!({})).await;
    let m = find(&list, "orkestr-examples.hello").expect("listed");
    assert_eq!(m["version"], "0.1.0");
    let installed = c.ok("modules.installed", json!({})).await;
    assert_eq!(installed["modules"][0]["module"]["manifest"]["contributes"]["panels"][0]["id"], "main");
    assert!(dir.path().join("modules/orkestr-examples.hello/pkg/ui/index.html").is_file());
    // an update shows the installed version
    let again = c.ok("modules.inspect", json!({ "packageBase64": b64(&bytes) })).await;
    assert_eq!(again["installedVersion"], "0.1.0");

    let list = c.ok("modules.uninstall", json!({ "id": "orkestr-examples.hello" })).await;
    assert!(find(&list, "orkestr-examples.hello").is_none());
    assert!(!dir.path().join("modules/orkestr-examples.hello").exists());
    assert_eq!(c.err("modules.uninstall", json!({ "id": "orkestr-examples.hello" })).await["code"], "not_found");
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn module_backend_tokens_events_invoke_and_emergency_stop() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start(config(dir.path(), &["plugins"])).await.unwrap();
    let key = trusted_key(&core).await;
    let (m, files) = module("acme.echo", Some(SERVE), &[]);
    let bytes = package::build(&m, &files, Some(&key)).unwrap();
    let mut c = Client::local(&core).await;
    install(&mut c, &bytes).await;

    // enabling starts the backend with the core URL and a scoped token
    let r = c.ok("modules.setEnabled", json!({ "id": "acme.echo", "enabled": true })).await;
    assert_eq!(find(&r, "acme.echo").unwrap()["enabled"], true);
    let (token, url) = backend_env(&mut c, "acme.echo", None).await;
    assert!(token.starts_with("okm_"), "{token}");
    assert_eq!(url, core.url);
    wait_state(&mut c, "acme.echo", "running").await;

    // a wrong module token is refused
    assert!(Client::connect(&core.url, "okm_0000").await.is_err());
    // the module connection: granted methods only
    let mut b = Client::connect(&url, &token).await.expect("module token");
    let projects = b.ok("projects.list", json!({})).await;
    assert!(projects["projects"].is_array());
    for (method, reason) in [
        ("tasks.list", "not_granted"),
        ("projects.create", "privileged"),
        ("secrets.list", "forbidden_area"),
        ("modules.setEnabled", "forbidden_area"),
        ("modules.install", "forbidden_area"),
        ("modules.call", "forbidden_area"),
        ("events.replay", "privileged"),
        ("nope.nothing", "unknown_method"),
    ] {
        let e = b.err(method, json!({})).await;
        assert_eq!(e["code"], "forbidden", "{method}: {e}");
        assert_eq!(e["data"]["reason"], reason, "{method}: {e}");
        assert_eq!(e["data"]["module"], "acme.echo");
    }
    let me = b.ok("modules.status", json!({})).await;
    assert_eq!((me["moduleId"].as_str(), me["state"].as_str()), (Some("acme.echo"), Some("running")));
    b.ok("modules.log", json!({ "level": "warn", "message": "hello from the backend" })).await;
    let logs = c.ok("modules.logs", json!({ "id": "acme.echo" })).await;
    assert!(logs["lines"].as_array().unwrap().iter().any(|l| l["line"] == "[warn] hello from the backend"));
    // self-service methods are for module connections only
    assert_eq!(c.err("modules.status", json!({})).await["code"], "forbidden");
    assert_eq!(c.err("modules.respond", json!({ "requestId": "x" })).await["code"], "forbidden");
    // refused module calls are audited
    let audit = core
        .services
        .security
        .audit
        .query(orkestr_security::AuditQuery { action_prefix: Some("tasks.".into()), ..Default::default() })
        .await
        .unwrap();
    assert!(
        audit.iter().any(|a| a.event.action == "tasks.list" && a.event.resource == "module:acme.echo"),
        "refusals are audited"
    );

    // header authentication with the module token works too
    let mut req = url.as_str().into_client_request().unwrap();
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
    let (ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let mut h = Client { ws, next: 0, events: Vec::new() };
    h.ok("projects.list", json!({})).await;
    assert_eq!(h.err("tasks.list", json!({})).await["code"], "forbidden");
    drop(h);

    // events: only granted kinds, never other modules' requests or emitted events
    b.subscribe(&["*"]).await;
    let mut local_events = Client::local(&core).await;
    local_events.subscribe(&["*"]).await;
    let bus = &core.services.events;
    bus.publish(NewEvent::new(EventKind::Log(LogPayload {
        level: LogLevel::Info,
        target: "test".into(),
        message: "not granted".into(),
        fields: json!({}),
    })))
    .await
    .unwrap();
    bus.publish(NewEvent::new(EventKind::ModuleInvoke(ModuleInvokePayload {
        module_id: "acme.other".into(),
        request_id: "foreign".into(),
        method: "x".into(),
        params: json!({}),
    })))
    .await
    .unwrap();
    let mut other = Client::connect(&url, &token).await.unwrap();
    other.ok("modules.emit", json!({ "name": "tick", "payload": { "n": 1 } })).await;
    c.ok("modules.setEnabled", json!({ "id": "dashboards", "enabled": true })).await;
    let (ev, skipped) = b.event_where(|e| e["kind"] == "ModulesChanged").await;
    assert!(ev["payload"]["modules"].as_array().unwrap().iter().any(|m| m["id"] == "acme.echo"));
    assert!(skipped.iter().all(|k| k == "ModulesChanged"), "foreign events reached the module: {skipped:?}");
    // the app sees the emitted event, never a module's invoke request
    let (emitted, skipped) = local_events.event_where(|e| e["kind"] == "ModuleEmitted").await;
    assert_eq!(emitted["payload"], json!({ "moduleId": "acme.echo", "name": "tick", "payload": { "n": 1 } }));
    assert!(!skipped.iter().any(|k| k == "ModuleInvoke"), "{skipped:?}");

    // invoke → ModuleInvoke (to the module only) → respond
    let invoke = |method: &'static str, timeout: Option<u32>| {
        let (u, t) = (core.url.clone(), core.token.clone());
        tokio::spawn(async move {
            let mut l = Client::connect(&u, &t).await.unwrap();
            let mut p = json!({ "moduleId": "acme.echo", "method": method, "params": { "name": "Ada" } });
            if let Some(ms) = timeout {
                p["timeoutMs"] = json!(ms);
            }
            l.call("modules.invoke", p).await
        })
    };
    let pending = invoke("greet", None);
    let (req, _) = b.event_where(|e| e["kind"] == "ModuleInvoke").await;
    assert_eq!(req["payload"]["method"], "greet");
    assert_eq!(req["payload"]["params"], json!({ "name": "Ada" }));
    let rid = req["payload"]["requestId"].as_str().unwrap().to_owned();
    // another module connection cannot answer for it (it is the same module here: unknown ids fail)
    assert_eq!(b.err("modules.respond", json!({ "requestId": "nope", "result": 1 })).await["code"], "not_found");
    b.ok("modules.respond", json!({ "requestId": rid, "result": "Hello, Ada!" })).await;
    let res = pending.await.unwrap();
    assert_eq!(res["ok"], true, "{res}");
    assert_eq!(res["result"]["result"], "Hello, Ada!");
    // a backend error
    let pending = invoke("fail", None);
    let (req, _) = b.event_where(|e| e["kind"] == "ModuleInvoke").await;
    let rid = req["payload"]["requestId"].as_str().unwrap().to_owned();
    b.ok("modules.respond", json!({ "requestId": rid, "error": { "code": "not_found", "message": "no such thing" } }))
        .await;
    let res = pending.await.unwrap();
    assert_eq!(res["error"]["code"], "not_found", "{res}");
    assert_eq!(res["error"]["data"]["moduleCode"], "not_found");
    // no answer: timeout
    let started = Instant::now();
    let res = invoke("slow", Some(300)).await.unwrap();
    assert_eq!(res["ok"], false);
    assert_eq!(res["error"]["data"]["reason"], "timeout", "{res}");
    assert!(started.elapsed() < Duration::from_secs(10));
    let (late, _) = b.event_where(|e| e["kind"] == "ModuleInvoke").await;
    let late_id = late["payload"]["requestId"].as_str().unwrap().to_owned();
    assert_eq!(b.err("modules.respond", json!({ "requestId": late_id, "result": 1 })).await["code"], "not_found");

    // modules.call: a module UI's core call within its permissions
    let r = c.ok("modules.call", json!({ "moduleId": "acme.echo", "method": "projects.list", "params": {} })).await;
    assert!(r["result"]["projects"].is_array());
    for method in ["tasks.list", "projects.create", "secrets.list", "modules.call", "events.replay"] {
        let e = c.err("modules.call", json!({ "moduleId": "acme.echo", "method": method, "params": {} })).await;
        assert_eq!(e["code"], "forbidden", "{method}: {e}");
        assert_eq!(e["data"]["module"], "acme.echo");
    }
    assert_eq!(
        c.err("modules.call", json!({ "moduleId": "acme.none", "method": "projects.list" })).await["code"],
        "not_found"
    );

    // emergency stop stops the backend and kills its token
    c.ok("emergency.stopAll", json!({})).await;
    wait_state(&mut c, "acme.echo", "stopped").await;
    let e = b.err("projects.list", json!({})).await;
    assert_eq!(e["data"]["reason"], "invalid_token", "{e}");
    c.ok("emergency.reset", json!({})).await;
    let e = c.err("modules.invoke", json!({ "moduleId": "acme.echo", "method": "greet" })).await;
    assert_eq!(e["code"], "conflict", "{e}");

    // start again: a new token
    let r = c.ok("modules.start", json!({ "id": "acme.echo" })).await;
    assert_eq!(r["module"]["id"], "acme.echo");
    let (token2, _) = backend_env(&mut c, "acme.echo", Some(&token)).await;
    assert_ne!(token2, token);
    let mut b2 = Client::connect(&url, &token2).await.expect("new token");
    b2.ok("projects.list", json!({})).await;
    let r = c.ok("modules.stop", json!({ "id": "acme.echo" })).await;
    assert_eq!(r["module"]["state"], "stopped");
    assert_eq!(b2.err("projects.list", json!({})).await["data"]["reason"], "invalid_token");

    // disabled: module_disabled for its UI calls
    c.ok("modules.setEnabled", json!({ "id": "acme.echo", "enabled": false })).await;
    let e = c.err("modules.call", json!({ "moduleId": "acme.echo", "method": "projects.list" })).await;
    assert_eq!(e["code"], "module_disabled");

    let list = c.ok("modules.uninstall", json!({ "id": "acme.echo" })).await;
    assert!(find(&list, "acme.echo").is_none());
    assert!(!dir.path().join("modules/acme.echo").exists());
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn crashing_backend_is_quarantined_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start(config(dir.path(), &["plugins"])).await.unwrap();
    let key = trusted_key(&core).await;
    let (m, files) = module("acme.crash", Some(CRASH), &[]);
    let mut c = Client::local(&core).await;
    install(&mut c, &package::build(&m, &files, Some(&key)).unwrap()).await;
    c.ok("modules.setEnabled", json!({ "id": "acme.crash", "enabled": true })).await;
    // three failures in a row (backoff 1 s + 2 s) → quarantine
    let m = wait_state(&mut c, "acme.crash", "failed").await;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let installed = c.ok("modules.installed", json!({})).await;
        if installed["modules"][0]["state"] == "quarantined" {
            break;
        }
        assert!(Instant::now() < deadline, "not quarantined: {installed} / {m}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let m = wait_state(&mut c, "acme.crash", "failed").await;
    assert!(m["error"].as_str().is_some_and(|e| !e.is_empty()), "the reason is shown: {m}");
    assert_eq!(c.err("modules.start", json!({ "id": "acme.crash" })).await["code"], "forbidden");
    // disabling clears the quarantine
    let r = c.ok("modules.setEnabled", json!({ "id": "acme.crash", "enabled": false })).await;
    assert_eq!(find(&r, "acme.crash").unwrap()["state"], "disabled");
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn requires_on_builtin_modules_resolve_through_the_catalogue() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start(config(dir.path(), &["plugins"])).await.unwrap();
    let key = trusted_key(&core).await;
    let mut c = Client::local(&core).await;
    let (m, files) = module("acme.board", None, &["dashboards"]);
    install(&mut c, &package::build(&m, &files, Some(&key)).unwrap()).await;
    let (m, files) = module("acme.bad", None, &["nosuchmodule"]);
    install(&mut c, &package::build(&m, &files, Some(&key)).unwrap()).await;

    // the required built-in module is off
    let e = c.err("modules.setEnabled", json!({ "id": "acme.board", "enabled": true })).await;
    assert_eq!(e["code"], "conflict");
    assert_eq!(e["data"], json!({ "module": "acme.board", "requires": ["dashboards"] }));
    let e = c.err("modules.setEnabled", json!({ "id": "acme.bad", "enabled": true })).await;
    assert_eq!(e["code"], "conflict");
    c.ok("modules.setEnabled", json!({ "id": "dashboards", "enabled": true })).await;
    let r = c.ok("modules.setEnabled", json!({ "id": "acme.board", "enabled": true })).await;
    assert_eq!(find(&r, "acme.board").unwrap()["state"], "running");
    assert_eq!(find(&r, "dashboards").unwrap()["requiredBy"], json!(["acme.board"]));

    // turning the built-in module off needs cascade
    let e = c.err("modules.setEnabled", json!({ "id": "dashboards", "enabled": false })).await;
    assert_eq!(e["code"], "conflict");
    assert_eq!(e["data"]["requiredBy"], json!(["acme.board"]));
    let r = c.ok("modules.setEnabled", json!({ "id": "dashboards", "enabled": false, "cascade": true })).await;
    assert_eq!(find(&r, "dashboards").unwrap()["enabled"], false);
    assert_eq!(find(&r, "acme.board").unwrap()["enabled"], false);
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn update_of_an_enabled_module_waits_for_disabled_builtin_requirements() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start(config(dir.path(), &["plugins", "dashboards"])).await.unwrap();
    let key = trusted_key(&core).await;
    let mut c = Client::local(&core).await;
    let (m, files) = module("acme.board", Some(SERVE), &["dashboards"]);
    install(&mut c, &package::build(&m, &files, Some(&key)).unwrap()).await;
    c.ok("modules.setEnabled", json!({ "id": "acme.board", "enabled": true })).await;
    wait_state(&mut c, "acme.board", "running").await;
    drop(c);
    core.shutdown().await;

    // restarted without the required built-in module: the backend is not started
    let core = orkestr_core::start(config(dir.path(), &["plugins"])).await.unwrap();
    let mut c = Client::local(&core).await;
    let waiting = wait_state(&mut c, "acme.board", "failed").await;
    assert!(waiting["error"].as_str().is_some_and(|e| e.contains("dashboards")), "{waiting}");

    // an update keeps it enabled but does not start the backend either
    let (mut m, files) = module("acme.board", Some(SERVE), &["dashboards"]);
    m.version = "1.0.1".into();
    let r = install(&mut c, &package::build(&m, &files, Some(&key)).unwrap()).await;
    assert_eq!(r["module"]["state"], "failed", "{r}");
    assert!(r["module"]["error"].as_str().is_some_and(|e| e.contains("dashboards")), "{r}");
    assert_eq!(r["status"]["state"], "stopped", "{r}");
    assert!(r["status"]["pid"].is_null(), "{r}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let installed = c.ok("modules.installed", json!({})).await;
    assert_eq!(installed["modules"][0]["state"], "stopped", "{installed}");
    assert_eq!(installed["modules"][0]["module"]["manifest"]["version"], "1.0.1");

    // enabling the requirement starts it
    c.ok("modules.setEnabled", json!({ "id": "dashboards", "enabled": true })).await;
    wait_state(&mut c, "acme.board", "running").await;
    backend_env(&mut c, "acme.board", None).await;
    core.shutdown().await;
}
