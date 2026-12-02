//! `system.restart` (Orkestr 2.1): a separately running `orkestrd` shuts down
//! gracefully and comes back on the same port with the same token, so a
//! client reconnects with the URL and token it had; the module state changed
//! before the restart is what the new process applies.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use orkestr_platform::Paths;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

/// The next JSON frame; `None` when the connection closed.
async fn recv(ws: &mut Ws, timeout: Duration) -> Option<Value> {
    loop {
        match tokio::time::timeout(timeout, ws.next()).await.expect("timeout")? {
            Ok(Message::Text(t)) => return Some(serde_json::from_str(t.as_str()).unwrap()),
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(other) => panic!("unexpected message {other:?}"),
        }
    }
}

/// Connects and authenticates; `None` while the core does not answer.
async fn connect(url: &str, token: &str) -> Option<Ws> {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.ok()?;
    send(&mut ws, json!({"type": "auth", "token": token})).await;
    let res = recv(&mut ws, Duration::from_secs(10)).await?;
    (res["ok"] == true).then_some(ws)
}

async fn call(ws: &mut Ws, id: &str, method: &str, params: Value) -> Value {
    send(ws, json!({"type": "req", "id": id, "method": method, "params": params})).await;
    loop {
        let v = recv(ws, Duration::from_secs(60)).await.expect("connection closed");
        if v["type"] == "res" && v["id"] == id {
            return v;
        }
    }
}

async fn ok(ws: &mut Ws, id: &str, method: &str, params: Value) -> Value {
    let res = call(ws, id, method, params).await;
    assert_eq!(res["ok"], true, "{method}: {res}");
    res["result"].clone()
}

fn spawn_orkestrd(dir: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_orkestrd"))
        .args(["--data-dir"])
        .arg(dir)
        .args(["--port", "0", "--background"])
        .env("ORKESTR_COMPUTER_BACKEND", "mock")
        .env("ORKESTR_SECRET_BACKEND", "memory")
        .env_remove("ORKESTR_MODULES")
        .env_remove("ORKESTR_HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start orkestrd")
}

/// Stops the process this test started (and the one it restarted into).
struct Cleanup {
    child: Child,
    restarted_pid: Option<u32>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(pid) = self.restarted_pid.filter(|p| *p != self.child.id()) {
            #[cfg(windows)]
            let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
            #[cfg(not(windows))]
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn orkestrd_restarts_on_request_with_the_same_port_token_and_module_state() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::from_root(dir.path());
    let mut cleanup = Cleanup { child: spawn_orkestrd(dir.path()), restarted_pid: None };

    // Discovery: `core.json` + `core.token` once the core serves.
    let deadline = Instant::now() + Duration::from_secs(90);
    let running = loop {
        if let Some(r) = orkestr_core::discovery::find_running(&paths).await {
            break r;
        }
        assert!(Instant::now() < deadline, "orkestrd did not start");
        if let Ok(Some(status)) = cleanup.child.try_wait() {
            panic!("orkestrd exited: {status}");
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let mut ws = connect(&running.url, &running.token).await.expect("connect");
    let before = ok(&mut ws, "1", "system.info", json!({})).await;
    assert_eq!(before["pid"], cleanup.child.id());

    // A module change, then the restart.
    ok(&mut ws, "2", "modules.setEnabled", json!({"id": "dashboards", "enabled": false, "cascade": false})).await;
    let restart = ok(&mut ws, "3", "system.restart", json!({})).await;
    assert_eq!(restart["pid"], before["pid"]);
    // The old process goes away: the connection closes.
    let closed = tokio::time::timeout(Duration::from_secs(60), async {
        while recv(&mut ws, Duration::from_secs(60)).await.is_some() {}
    })
    .await;
    assert!(closed.is_ok(), "the old core kept the connection open");

    // Same URL, same token: the client just reconnects.
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut ws = loop {
        if let Some(ws) = connect(&running.url, &running.token).await {
            break ws;
        }
        assert!(Instant::now() < deadline, "orkestrd did not come back on {}", running.url);
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    let after = ok(&mut ws, "4", "system.info", json!({})).await;
    cleanup.restarted_pid = after["pid"].as_u64().map(|p| u32::try_from(p).unwrap());
    assert_ne!(after["startedAt"], before["startedAt"], "a new core session");
    assert_eq!(after["dataDir"], before["dataDir"]);
    if cfg!(windows) {
        assert_ne!(after["pid"], before["pid"], "Windows starts a new process");
    }
    assert!(!after["recoveredFromCrash"].as_bool().unwrap(), "the old core shut down cleanly");
    let modules = ok(&mut ws, "5", "modules.list", json!({})).await;
    let dashboards = modules["modules"].as_array().unwrap().iter().find(|m| m["id"] == "dashboards").unwrap();
    assert_eq!(dashboards["enabled"], false, "{dashboards}");
    // The handoff is single use and gone.
    assert!(!dir.path().join("restart-handoff.json").exists() && !paths.data_dir.join("restart-handoff.json").exists());
    // Discovery names the restarted core (core.json is written just after the
    // listener starts serving, so give it a moment under load).
    let deadline = Instant::now() + Duration::from_secs(30);
    let rediscovered = loop {
        if let Some(found) = orkestr_core::discovery::find_running(&paths).await {
            break found;
        }
        assert!(Instant::now() < deadline, "core.json of the new core");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    assert_eq!(
        (rediscovered.url.as_str(), rediscovered.token.as_str()),
        (running.url.as_str(), running.token.as_str())
    );
}

#[tokio::test]
async fn an_embedded_core_refuses_to_restart_itself() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_app::start(orkestr_core::CoreConfig::for_tests(dir.path())).await.unwrap();
    let mut ws = connect(&core.url, &core.token).await.expect("connect");
    let res = call(&mut ws, "1", "system.restart", json!({})).await;
    assert_eq!(res["ok"], false, "{res}");
    assert_eq!(res["error"]["code"], "conflict", "{res}");
    assert!(!core.restart_requested().is_cancelled());
    core.shutdown().await;
}
