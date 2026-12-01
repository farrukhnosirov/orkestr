//! `detective.settings` / `setSettings` over a real WebSocket (ADR-0042; moved
//! out of the core's `monitor_config_rpc.rs`).

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use orkestr_core::CoreConfig;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

/// The module crates under test (the core links no module crate by itself).
fn linked() -> Vec<std::sync::Arc<dyn orkestr_core::Module>> {
    vec![orkestr_mod_detective::DetectiveModule::linked()]
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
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

async fn connect(core: &orkestr_core::CoreHandle) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(core.url.as_str()).await.unwrap();
    send(&mut ws, json!({"type": "auth", "token": core.token})).await;
    let res = recv(&mut ws).await;
    assert_eq!(res["ok"], true, "{res}");
    ws
}

async fn call(ws: &mut Ws, id: &str, method: &str, params: Value) -> Value {
    send(ws, json!({"type": "req", "id": id, "method": method, "params": params})).await;
    loop {
        let v = recv(ws).await;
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

async fn err(ws: &mut Ws, id: &str, method: &str, params: Value) {
    let res = call(ws, id, method, params).await;
    assert_eq!(res["ok"], false, "{method} ({id}) should fail: {res}");
}

#[tokio::test]
async fn detective_settings_round_trip_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    let core = orkestr_core::start_with(CoreConfig::with_data_dir(dir.path()), linked()).await.unwrap();
    let mut ws = connect(&core).await;
    let s = ok(&mut ws, "s0", "detective.settings", json!({})).await;
    assert_eq!(s, json!({"autoOpenOnAlert": false, "defaultBudgetUsd": 2.0, "maxFixAttempts": 2}));
    let bad = [
        json!({"autoOpenOnAlert": true, "defaultBudgetUsd": 0.0, "maxFixAttempts": 2}),
        json!({"autoOpenOnAlert": true, "defaultBudgetUsd": 1000.01, "maxFixAttempts": 2}),
        json!({"autoOpenOnAlert": true, "defaultBudgetUsd": 5.0, "maxFixAttempts": 0}),
        json!({"autoOpenOnAlert": true, "defaultBudgetUsd": 5.0, "maxFixAttempts": 6}),
    ];
    for (i, p) in bad.into_iter().enumerate() {
        err(&mut ws, &format!("b{i}"), "detective.setSettings", p).await;
    }
    assert_eq!(ok(&mut ws, "s1", "detective.settings", json!({})).await, s, "a refused save changed nothing");
    let want = json!({"autoOpenOnAlert": true, "defaultBudgetUsd": 1000.0, "maxFixAttempts": 5});
    assert_eq!(ok(&mut ws, "set", "detective.setSettings", want.clone()).await, want);
    drop(ws);
    core.shutdown().await;
    let core = orkestr_core::start_with(CoreConfig::with_data_dir(dir.path()), linked()).await.unwrap();
    let mut ws = connect(&core).await;
    assert_eq!(ok(&mut ws, "s2", "detective.settings", json!({})).await, want);
    drop(ws);
    core.shutdown().await;
}
