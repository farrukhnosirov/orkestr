//! The `computer` module crate over a real WebSocket: lazy services (none
//! while the module is off), the local-only methods, *Stop All AI* and
//! switching the module on / off at run time.
//!
//! Runs only with `ORKESTR_COMPUTER_BACKEND=mock` (never drives the real
//! desktop); otherwise the test returns early.

use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use orkestr_computer::cursor::CursorService;
use orkestr_computer::ComputerService;
use orkestr_core::{CoreConfig, ModulesOverride};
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

fn mock_backend() -> bool {
    let ok = std::env::var(orkestr_mod_computer::BACKEND_ENV).is_ok_and(|v| v == "mock");
    if !ok {
        eprintln!("skipped: set ORKESTR_COMPUTER_BACKEND=mock to run the computer module tests");
    }
    ok
}

#[tokio::test(flavor = "multi_thread")]
async fn services_live_only_while_the_module_runs() {
    if !mock_backend() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        modules_override: Some(ModulesOverride::Only(vec!["computer".into()])),
        ..CoreConfig::for_tests(dir.path().join("data"))
    };
    let core = orkestr_core::start_with(config, vec![orkestr_mod_computer::ComputerModule::linked()]).await.unwrap();
    let s = Arc::clone(&core.services);
    assert!(s.modules.is_active("computer"));
    assert!(s.module_service::<ComputerService>().is_some() && s.module_service::<CursorService>().is_some());
    let mut c = Client::connect(&core).await;

    let status = c.ok("computer.status", json!({})).await;
    assert_eq!(status["backend"], "mock", "{status}");
    assert!(status["catalogueCommands"].as_u64().unwrap() > 0, "{status}");
    c.ok("computer.cursorStatus", json!({})).await;
    c.ok("computer.listSets", json!({})).await;
    let stopped = c.ok("emergency.stopAll", json!({})).await;
    assert!(stopped["otherStopped"].is_number(), "{stopped}");
    c.ok("emergency.reset", json!({})).await;

    // off: the services are gone, the methods gated
    c.ok("modules.setEnabled", json!({"id": "computer", "enabled": false})).await;
    assert!(!s.modules.is_active("computer"));
    assert!(s.module_service::<ComputerService>().is_none() && s.module_service::<CursorService>().is_none());
    let e = c.err("computer.status", json!({})).await;
    assert_eq!(e["code"], "module_disabled");
    assert_eq!(e["data"], json!({"module": "computer"}));

    // on again: fresh services
    let r = c.ok("modules.setEnabled", json!({"id": "computer", "enabled": true})).await;
    assert_eq!(r["restartRequired"], false);
    assert!(s.module_service::<ComputerService>().is_some());
    c.ok("computer.status", json!({})).await;
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disabled_module_creates_nothing() {
    if !mock_backend() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let config = CoreConfig {
        modules_override: Some(ModulesOverride::Only(Vec::new())),
        ..CoreConfig::for_tests(dir.path().join("data"))
    };
    let core = orkestr_core::start_with(config, vec![orkestr_mod_computer::ComputerModule::linked()]).await.unwrap();
    assert!(core.services.module_service::<ComputerService>().is_none());
    assert_eq!(core.services.modules.tasks_started("computer"), 0);
    let mut c = Client::connect(&core).await;
    assert_eq!(c.err("computer.cursorStart", json!({"task": "x"})).await["code"], "module_disabled");
    c.ok("emergency.stopAll", json!({})).await;
    core.shutdown().await;
}
