//! End-to-end `architecture.*` over a real WebSocket: a fixture repository
//! is mapped, changed, refreshed and diffed (moved from `orkestr-core`'s
//! `insight_rpc`).

use std::path::Path;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use orkestr_core::CoreConfig;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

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

struct Client {
    ws: Ws,
    next: u64,
    events: Vec<Value>,
}

impl Client {
    async fn connect(core: &orkestr_core::CoreHandle) -> Self {
        let (mut ws, _) = tokio_tungstenite::connect_async(core.url.as_str()).await.unwrap();
        send(&mut ws, json!({"type": "auth", "token": core.token})).await;
        let res = recv(&mut ws).await;
        assert_eq!(res["ok"], true, "{res}");
        Self { ws, next: 0, events: Vec::new() }
    }

    async fn raw(&mut self, frame: Value, id: &str) -> Value {
        send(&mut self.ws, frame).await;
        loop {
            let v = recv(&mut self.ws).await;
            match v["type"].as_str() {
                Some("res") if v["id"] == id => return v,
                Some("event") => self.events.push(v),
                _ => panic!("unexpected frame {v}"),
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = format!("r{}", self.next);
        self.raw(json!({"type": "req", "id": id, "method": method, "params": params}), &id).await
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

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A small polyglot repository: Cargo workspace (api + shared), an npm web
/// app, docker-compose with postgres + redis, SQL migrations, OpenAPI.
fn fixture(root: &Path) {
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"crates/api\", \"crates/shared\"]\n");
    write(
        root,
        "crates/api/Cargo.toml",
        "[package]\nname = \"api\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = { path = \"../shared\" }\naxum = \"0.8\"\nsqlx = \"0.8\"\n",
    );
    write(
        root,
        "crates/api/src/main.rs",
        "use axum::{routing::get, Router};\nfn main() {\n    let app = Router::new().route(\"/health\", get(health)).route(\"/users/{id}\", get(user));\n}\n",
    );
    write(
        root,
        "crates/shared/Cargo.toml",
        "[package]\nname = \"shared\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n",
    );
    write(root, "crates/shared/src/lib.rs", "pub fn hello() {}\n");
    write(
        root,
        "web/package.json",
        "{\"name\": \"web\", \"version\": \"1.0.0\", \"dependencies\": {\"react\": \"^18\"}}\n",
    );
    write(root, "web/src/main.ts", "import React from 'react';\nexport const x = 1;\n");
    write(
        root,
        "docker-compose.yml",
        "services:\n  api:\n    build: .\n    ports:\n      - \"8080:8080\"\n    depends_on:\n      - db\n  db:\n    image: postgres:16\n  cache:\n    image: redis:7\n",
    );
    write(root, "migrations/0001_init.sql", "CREATE TABLE users (id INTEGER PRIMARY KEY);\n");
    write(
        root,
        "openapi.yaml",
        "openapi: 3.0.0\ninfo:\n  title: Demo\n  version: '1'\npaths:\n  /users:\n    get:\n      summary: list\n",
    );
}

fn node_ids(map: &Value) -> Vec<String> {
    map["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_owned()).collect()
}

fn kinds(map: &Value, kind: &str) -> usize {
    map["nodes"].as_array().unwrap().iter().filter(|n| n["kind"] == kind).count()
}

#[tokio::test]
async fn architecture_map_refresh_and_diff_over_ws() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    fixture(&root);
    let core = orkestr_core::start_with(
        CoreConfig::with_data_dir(dir.path().join("data")),
        vec![orkestr_mod_architecture::ArchitectureModule::linked()],
    )
    .await
    .unwrap();
    let mut c = Client::connect(&core).await;
    let pid = c.ok("projects.create", json!({"name": "Fixture", "rootPath": root.to_string_lossy()})).await["project"]
        ["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sub = c.raw(json!({"type": "sub", "id": "s1", "topics": [format!("project:{pid}")]}), "s1").await;
    assert_eq!(sub["ok"], true);

    // Diff before any snapshot → not_found; first map scans.
    assert_eq!(c.err("architecture.diff", json!({"projectId": pid})).await["code"], "not_found");
    let first = c.ok("architecture.map", json!({"projectId": pid})).await;
    let map = &first["map"];
    let ids = node_ids(map);
    assert!(ids.iter().any(|i| i.contains("api")), "{ids:?}");
    assert!(ids.iter().any(|i| i.contains("shared")), "{ids:?}");
    assert!(ids.iter().any(|i| i.contains("web")), "{ids:?}");
    assert!(kinds(map, "Module") >= 3, "{map}");
    assert!(kinds(map, "Service") >= 1, "{map}");
    assert!(kinds(map, "Database") >= 2, "postgres + redis (+ migrations): {map}");
    assert!(kinds(map, "Api") >= 1, "{map}");
    assert!(kinds(map, "External") >= 1, "{map}");
    assert!(map["stats"]["routes"].as_u64().unwrap() >= 2, "{}", map["stats"]);
    let edges = map["edges"].as_array().unwrap();
    assert!(
        edges.iter().any(|e| e["kind"] == "DependsOn"
            && e["from"].as_str().unwrap().contains("api")
            && e["to"].as_str().unwrap().contains("shared")),
        "api → shared manifest edge: {edges:?}"
    );
    assert_eq!(first["snapshots"].as_array().unwrap().len(), 1);
    let first_id = map["snapshotId"].as_str().unwrap().to_owned();

    // A second map call reuses the snapshot; an unchanged refresh stores nothing.
    let again = c.ok("architecture.map", json!({"projectId": pid})).await;
    assert_eq!(again["map"]["snapshotId"], first_id.as_str());
    let same = c.ok("architecture.refresh", json!({"projectId": pid})).await;
    assert_eq!(same["changed"], false);

    // Add a module with a route → new snapshot + diff.
    write(
        &root,
        "crates/billing/Cargo.toml",
        "[package]\nname = \"billing\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = { path = \"../shared\" }\n",
    );
    write(&root, "crates/billing/src/lib.rs", "pub fn bill() {}\n");
    write(&root, "Cargo.toml", "[workspace]\nmembers = [\"crates/api\", \"crates/shared\", \"crates/billing\"]\n");
    let changed = c.ok("architecture.refresh", json!({"projectId": pid})).await;
    assert_eq!(changed["changed"], true, "{changed}");
    let diff = &changed["diff"];
    assert!(diff["addedNodes"].as_array().unwrap().iter().any(|n| n["name"] == "billing"), "billing added: {diff}");
    let second_id = changed["map"]["snapshotId"].as_str().unwrap().to_owned();
    assert_ne!(first_id, second_id);
    let d = c.ok("architecture.diff", json!({"projectId": pid})).await["diff"].clone();
    assert_eq!(d["fromSnapshotId"], first_id.as_str());
    assert_eq!(d["toSnapshotId"], second_id.as_str());
    let back =
        c.ok("architecture.diff", json!({"projectId": pid, "from": second_id, "to": first_id})).await["diff"].clone();
    assert!(back["removedNodes"].as_array().unwrap().iter().any(|n| n["name"] == "billing"), "{back}");
    let old = c.ok("architecture.map", json!({"projectId": pid, "snapshotId": first_id})).await;
    assert_eq!(old["map"]["snapshotId"], first_id.as_str());
    assert_eq!(old["snapshots"].as_array().unwrap().len(), 2);

    // Full refresh works; the change event was published.
    c.ok("architecture.refresh", json!({"projectId": pid, "full": true})).await;
    assert!(
        c.events.iter().any(|e| e["event"]["kind"] == "ArchitectureMapUpdated"),
        "ArchitectureMapUpdated published"
    );

    // Errors.
    assert_eq!(c.err("architecture.map", json!({"projectId": pid, "snapshotId": "nope"})).await["code"], "not_found");
    assert_eq!(c.err("architecture.refresh", json!({})).await["code"], "bad_request");
    let rootless = c.ok("projects.create", json!({"name": "NoRoot"})).await["project"]["id"].clone();
    assert_eq!(c.err("architecture.map", json!({"projectId": rootless})).await["code"], "bad_request");
    core.shutdown().await;
}
