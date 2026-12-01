//! `modules.*` (Orkestr 2.0) over a real WebSocket: selection, dependency
//! resolution and cascade, the `module_disabled` gate (local and remote
//! callers), enabling / disabling on the fly, and that a disabled module starts
//! no background work.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use orkestr_core::rpc::{build_router, Principal, RemotePrincipal, RpcContext};
use orkestr_core::{CoreConfig, ModulesOverride};
use orkestr_protocol::event::EventKind;
use orkestr_protocol::policy::Role;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Client {
    ws: Ws,
    next: u64,
}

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

impl Client {
    async fn connect(core: &orkestr_core::CoreHandle) -> Self {
        let (mut ws, _) = tokio_tungstenite::connect_async(core.url.as_str()).await.unwrap();
        ws.send(Message::Text(json!({"type": "auth", "token": core.token}).to_string().into())).await.unwrap();
        assert_eq!(recv(&mut ws).await["ok"], true);
        Self { ws, next: 0 }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = format!("r{}", self.next);
        let frame = json!({"type": "req", "id": id, "method": method, "params": params});
        self.ws.send(Message::Text(frame.to_string().into())).await.unwrap();
        loop {
            let v = recv(&mut self.ws).await;
            if v["type"] == "res" && v["id"] == id {
                return v;
            }
        }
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
}

/// Stands in for the `voice` module crate: the core tests link no module
/// crate (`orkestr-mod-voice` has its own tests; `orkestr-app` links them all).
struct VoiceProbe;

#[async_trait::async_trait]
impl orkestr_core::Module for VoiceProbe {
    fn id(&self) -> &'static str {
        "voice"
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        Vec::new()
    }
    async fn start(&self, _ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        Ok(0)
    }
}

/// Stands in for a module crate that cannot start again in the same process
/// (`restartable() == false`); the real `monitor` crate restarts cleanly.
struct OneShotProbe;

#[async_trait::async_trait]
impl orkestr_core::Module for OneShotProbe {
    fn id(&self) -> &'static str {
        "monitor"
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        Vec::new()
    }
    fn restartable(&self) -> bool {
        false
    }
    async fn start(&self, _ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        Ok(1)
    }
}

/// Stands in for the `architecture` module crate: a module with one
/// background task (the real crate has its own tests).
struct ArchitectureProbe;

#[async_trait::async_trait]
impl orkestr_core::Module for ArchitectureProbe {
    fn id(&self) -> &'static str {
        "architecture"
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        Vec::new()
    }
    async fn start(&self, ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        ctx.spawn(std::future::pending());
        Ok(1)
    }
}

/// Stands in for a module crate without background work (`remote`, `sync`:
/// the real crates have their own tests).
struct Probe(&'static str);

#[async_trait::async_trait]
impl orkestr_core::Module for Probe {
    fn id(&self) -> &'static str {
        self.0
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        Vec::new()
    }
    async fn start(&self, ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        if self.0 == "remote" {
            // the device registry's gate: no rate limit, no step-up in these tests
            ctx.provide(std::sync::Arc::new(orkestr_core::remote::RemoteAccess(std::sync::Arc::new(OpenGate))));
        }
        Ok(0)
    }
}

orkestr_protocol::rpc_method!(
    /// `benchmarks.models` of the probe below (the real marker lives in `orkestr-mod-benchmarks`).
    BenchmarksModels, "benchmarks.models", orkestr_protocol::methods::Empty, orkestr_protocol::methods::Empty
);

/// Stands in for the `benchmarks` module crate: declares one method with its
/// policy (remote callers are authorized before the module gate), no handler.
struct BenchmarksProbe;

#[async_trait::async_trait]
impl orkestr_core::Module for BenchmarksProbe {
    fn id(&self) -> &'static str {
        "benchmarks"
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
        vec![ModuleMethod::of::<BenchmarksModels>(MethodPolicy::read())]
    }
    async fn start(&self, _ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        Ok(0)
    }
}

orkestr_protocol::rpc_method!(
    /// `dashboards.list` of the probe below (the real marker lives in `orkestr-mod-dashboards`).
    DashboardsList, "dashboards.list", orkestr_protocol::methods::Empty, orkestr_protocol::methods::Empty
);

/// Stands in for the `dashboards` module crate: declares `dashboards.list`
/// with its policy (remote callers are authorized before the module gate),
/// no handler.
struct DashboardsProbe;

#[async_trait::async_trait]
impl orkestr_core::Module for DashboardsProbe {
    fn id(&self) -> &'static str {
        "dashboards"
    }
    fn register_rpc(&self, _router: &mut orkestr_core::rpc::RpcRouter) {}
    fn methods(&self) -> Vec<orkestr_protocol::policy::ModuleMethod> {
        use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
        vec![ModuleMethod::of::<DashboardsList>(MethodPolicy::read())]
    }
    async fn start(&self, _ctx: &orkestr_core::ModuleCtx) -> Result<u64, String> {
        Ok(0)
    }
}

/// A [`orkestr_core::remote::RemoteGate`] that never throttles.
struct OpenGate;

impl orkestr_core::remote::RemoteGate for OpenGate {
    fn check_rate(
        &self,
        _device: orkestr_domain::DeviceId,
        _class: orkestr_protocol::policy::RateClass,
    ) -> Result<(), std::time::Duration> {
        Ok(())
    }
    fn issue_step_up(&self, _device: orkestr_domain::DeviceId, _method: &str, _hash: &[u8; 32]) -> String {
        "challenge".into()
    }
    fn verify_step_up(
        &self,
        _device: orkestr_domain::DeviceId,
        _method: &str,
        _hash: &[u8; 32],
        _assertion: &Value,
    ) -> Result<(), String> {
        Err("no step-up in tests".into())
    }
}

fn linked() -> Vec<std::sync::Arc<dyn orkestr_core::Module>> {
    vec![
        std::sync::Arc::new(BenchmarksProbe),
        std::sync::Arc::new(VoiceProbe),
        std::sync::Arc::new(OneShotProbe),
        std::sync::Arc::new(DashboardsProbe),
        std::sync::Arc::new(ArchitectureProbe),
        std::sync::Arc::new(Probe("remote")),
        std::sync::Arc::new(Probe("sync")),
    ]
}

fn config(dir: &std::path::Path, only: &[&str]) -> CoreConfig {
    CoreConfig {
        modules_override: Some(ModulesOverride::Only(only.iter().map(|s| (*s).to_owned()).collect())),
        ..CoreConfig::for_tests(dir)
    }
}

fn module<'a>(list: &'a Value, id: &str) -> &'a Value {
    list["modules"].as_array().unwrap().iter().find(|m| m["id"] == id).unwrap_or_else(|| panic!("no module {id}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_modules_start_nothing_and_are_gated() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start_with(config(dir.path(), &["voice"]), linked()).await.unwrap();
    let reg = &core.services.modules;
    // no background work of a disabled module
    for id in ["architecture", "benchmarks", "codex", "claudeCode", "editorExtensions", "vscode", "remote", "cluster"] {
        assert!(!reg.is_active(id), "{id} must not run");
        assert_eq!(reg.tasks_started(id), 0, "{id} started background tasks");
    }
    assert!(reg.is_active("voice"));
    let mut c = Client::connect(&core).await;

    let list = c.ok("modules.list", json!({})).await;
    assert_eq!(list["modules"][0]["id"], "core");
    assert_eq!(list["modules"][0]["kind"], "core");
    assert_eq!(module(&list, "voice")["state"], "running");
    assert_eq!(module(&list, "architecture")["state"], "disabled");
    assert_eq!(module(&list, "architecture")["enabled"], false);
    assert_eq!(module(&list, "sync")["requires"], json!(["remote"]));
    assert_eq!(module(&list, "remote")["requiredBy"], json!(["sync", "cluster"]));

    // the gate: every method of a disabled module, core methods pass
    let e = c.err("dashboards.list", json!({})).await;
    assert_eq!(e["code"], "module_disabled");
    assert_eq!(e["data"], json!({"module": "dashboards"}));
    // Mission Control (`dashboard.*`) is core: never gated
    assert!(reg.check_method("dashboard.snapshot").is_ok());
    assert_eq!(c.err("nodes.enroll", json!({})).await["data"]["module"], "cluster");
    assert_eq!(c.err("computer.cursorStatus", json!({})).await["data"]["module"], "computer");
    c.ok("nodes.list", json!({})).await;
    c.ok("projects.list", json!({})).await;

    // enabling on the fly starts the background work and opens the methods
    let mut sub = core.services.events.subscribe_internal_all();
    let r = c.ok("modules.setEnabled", json!({"id": "architecture", "enabled": true})).await;
    assert_eq!(r["restartRequired"], false);
    assert_eq!(module(&r, "architecture")["state"], "running");
    assert!(reg.is_active("architecture"));
    assert!(reg.tasks_started("architecture") >= 1);
    let changed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(orkestr_events::Received::Event(ev)) = sub.recv().await {
                if let EventKind::ModulesChanged(p) = &ev.kind {
                    return p.modules.clone();
                }
            }
        }
    })
    .await
    .expect("ModulesChanged");
    assert!(changed.iter().any(|m| m.id == "architecture" && m.enabled));
    c.ok("modules.setEnabled", json!({"id": "dashboards", "enabled": true, "cascade": false})).await;
    // the gate opens (the probe stands in for the `dashboards` crate: no handler)
    assert!(reg.check_method("dashboards.list").is_ok());

    // disabling stops it again
    let r = c.ok("modules.setEnabled", json!({"id": "architecture", "enabled": false})).await;
    assert_eq!(module(&r, "architecture")["state"], "disabled");
    assert!(!reg.is_active("architecture"));
    assert_eq!(c.err("architecture.map", json!({})).await["code"], "module_disabled");

    // dependencies: enabling pulls requirements, disabling needs cascade
    let r = c.ok("modules.setEnabled", json!({"id": "sync", "enabled": true})).await;
    assert_eq!(module(&r, "remote")["enabled"], true);
    assert_eq!(module(&r, "sync")["state"], "running");
    assert!(reg.is_active("remote") && reg.is_active("sync"));
    let e = c.err("modules.setEnabled", json!({"id": "remote", "enabled": false})).await;
    assert_eq!(e["code"], "conflict");
    assert_eq!(e["data"], json!({"module": "remote", "requiredBy": ["sync"]}));
    assert!(reg.is_enabled("remote"), "nothing changed on conflict");
    let r = c.ok("modules.setEnabled", json!({"id": "remote", "enabled": false, "cascade": true})).await;
    assert_eq!(module(&r, "remote")["state"], "disabled");
    assert_eq!(module(&r, "sync")["state"], "disabled");
    assert!(!reg.is_active("sync"));

    // one-shot modules: a second start in the same process needs a restart
    let r = c.ok("modules.setEnabled", json!({"id": "monitor", "enabled": true})).await;
    assert_eq!(module(&r, "monitor")["state"], "running");
    c.ok("modules.setEnabled", json!({"id": "monitor", "enabled": false})).await;
    let r = c.ok("modules.setEnabled", json!({"id": "monitor", "enabled": true})).await;
    assert_eq!(module(&r, "monitor")["state"], "restartRequired");
    assert_eq!(r["restartRequired"], true);

    // the core and unknown ids
    assert_eq!(c.err("modules.setEnabled", json!({"id": "core", "enabled": false})).await["code"], "bad_request");
    assert_eq!(c.err("modules.setEnabled", json!({"id": "nope", "enabled": true})).await["code"], "not_found");

    // the selection is persisted
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("config").join("modules.json")).unwrap())
            .unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["enabled"]["dashboards"], true);
    assert_eq!(saved["enabled"]["architecture"], false);
    assert_eq!(saved["enabled"]["remote"], false);

    // emergency stop and shutdown only touch running modules
    c.ok("emergency.stopAll", json!({})).await;
    c.ok("emergency.reset", json!({})).await;
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_callers_get_module_disabled() {
    let dir = tempfile::tempdir().unwrap();
    // remote callers exist only while the `remote` module runs (its device gate)
    let core = orkestr_core::start_with(config(dir.path(), &["voice", "remote"]), linked()).await.unwrap();
    let router = build_router();
    let ctx = RpcContext {
        services: std::sync::Arc::clone(&core.services),
        session_id: orkestr_domain::SessionId::new(),
        correlation_id: orkestr_domain::CorrelationId::new(),
        principal: Principal::Remote(RemotePrincipal {
            device_id: orkestr_domain::DeviceId::new(),
            role: Role::Admin,
            remote_terminal: false,
            project_ids: Vec::new(),
            coordinator: false,
            trust_level: None,
        }),
    };
    let e = router.dispatch(ctx.clone(), "dashboards.list", json!({})).await.unwrap_err();
    assert_eq!(e.code.as_str(), "module_disabled");
    assert_eq!(e.data, Some(json!({"module": "dashboards"})));
    let e = router.dispatch(ctx.clone(), "benchmarks.models", json!({})).await.unwrap_err();
    assert_eq!(e.code.as_str(), "module_disabled");
    // core reads pass, switching modules stays local
    let list = router.dispatch(ctx.clone(), "modules.list", json!({})).await.unwrap();
    assert_eq!(list["modules"][0]["id"], "core");
    let e = router.dispatch(ctx.clone(), "modules.setEnabled", json!({"id": "dashboards", "enabled": true})).await;
    assert_eq!(e.unwrap_err().code.as_str(), "forbidden");
    // once enabled locally, the remote call goes through
    let local = RpcContext { principal: Principal::Local, ..ctx.clone() };
    router.dispatch(local, "modules.setEnabled", json!({"id": "dashboards", "enabled": true})).await.unwrap();
    // past the gate (the probe has no handler)
    let e = router.dispatch(ctx, "dashboards.list", json!({})).await.unwrap_err();
    assert_ne!(e.code.as_str(), "module_disabled");
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn installer_seed_and_catalogue_defaults() {
    if std::env::var("ORKESTR_MODULES").is_ok() {
        eprintln!("ORKESTR_MODULES is set: the default selection cannot be observed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let seed = dir.path().join("modules.default.json");
    std::fs::write(&seed, r#"{"version":1,"enabled":{"voice":false,"benchmarks":false}}"#).unwrap();
    let cfg = CoreConfig { modules_seed: Some(seed), modules_override: None, ..CoreConfig::for_tests(dir.path()) };
    let core = orkestr_core::start_with(cfg, linked()).await.unwrap();
    let reg = &core.services.modules;
    assert!(dir.path().join("config").join("modules.json").exists(), "seed copied");
    assert!(!reg.is_enabled("voice") && !reg.is_enabled("benchmarks"));
    assert_eq!(reg.tasks_started("benchmarks"), 0);
    // catalogue defaults: the computer assistant, remote access, sync, cluster are off
    for id in ["computer", "remote", "sync", "cluster"] {
        assert!(!reg.is_enabled(id), "{id} is off by default");
    }
    assert!(reg.is_active("architecture") && reg.tasks_started("architecture") >= 1);
    let mut c = Client::connect(&core).await;
    assert_eq!(c.err("voice.listEngines", json!({})).await["data"]["module"], "voice");
    core.shutdown().await;
}

/// The core serves remote callers only while the `remote` module runs (its
/// device registry gates every call); the refusal is audited.
#[tokio::test(flavor = "multi_thread")]
async fn remote_callers_need_the_remote_module() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start_with(config(dir.path(), &["voice"]), linked()).await.unwrap();
    let router = build_router();
    let ctx = RpcContext {
        services: std::sync::Arc::clone(&core.services),
        session_id: orkestr_domain::SessionId::new(),
        correlation_id: orkestr_domain::CorrelationId::new(),
        principal: Principal::Remote(RemotePrincipal {
            device_id: orkestr_domain::DeviceId::new(),
            role: Role::Admin,
            remote_terminal: false,
            project_ids: Vec::new(),
            coordinator: false,
            trust_level: None,
        }),
    };
    let e = router.dispatch(ctx.clone(), "projects.list", json!({})).await.unwrap_err();
    assert_eq!(e.code.as_str(), "module_disabled");
    assert_eq!(e.data, Some(json!({"module": "remote"})));
    let audit = core.services.security.audit.query(Default::default()).await.unwrap();
    assert!(format!("{audit:?}").contains("remote.call"), "the refusal is audited");
    // local callers are not affected
    let local = RpcContext { principal: Principal::Local, ..ctx };
    router.dispatch(local, "projects.list", json!({})).await.unwrap();
    core.shutdown().await;
}
