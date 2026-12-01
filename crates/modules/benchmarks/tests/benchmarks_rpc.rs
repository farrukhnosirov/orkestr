//! End-to-end over a real WebSocket: `benchmarks.*` (collection from a real
//! Mock agent run, post-merge bug attribution, router statistics; moved from
//! `orkestr-core`'s former `context_benchmarks_rpc`, now `context_rpc`).

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use orkestr_core::CoreConfig;
use orkestr_domain::{ModelRef, ProviderId};
use orkestr_mod_benchmarks::{BenchmarkStats, BenchmarksModule};
use orkestr_providers::ModelStatsSource;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Client {
    ws: Ws,
    next: u64,
}

impl Client {
    async fn connect(core: &orkestr_core::CoreHandle) -> Self {
        let (ws, _) = tokio_tungstenite::connect_async(core.url.as_str()).await.unwrap();
        let mut c = Self { ws, next: 0 };
        c.send(json!({"type": "auth", "token": core.token})).await;
        let res = c.recv().await;
        assert_eq!(res["ok"], true, "{res}");
        c
    }

    async fn send(&mut self, v: Value) {
        self.ws.send(Message::Text(v.to_string().into())).await.unwrap();
    }

    async fn recv(&mut self) -> Value {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(30), self.ws.next())
                .await
                .expect("timeout")
                .expect("closed")
                .unwrap();
            match msg {
                Message::Text(t) => return serde_json::from_str(t.as_str()).unwrap(),
                Message::Ping(_) | Message::Pong(_) => continue,
                other => panic!("unexpected message {other:?}"),
            }
        }
    }

    async fn call_raw(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = format!("r{}", self.next);
        self.send(json!({"type": "req", "id": id, "method": method, "params": params})).await;
        loop {
            let v = self.recv().await;
            if v["type"] == "res" && v["id"] == id {
                return v;
            }
        }
    }

    async fn ok(&mut self, method: &str, params: Value) -> Value {
        let res = self.call_raw(method, params).await;
        assert_eq!(res["ok"], true, "{method} failed: {res}");
        res["result"].clone()
    }

    async fn err(&mut self, method: &str, params: Value) -> Value {
        let res = self.call_raw(method, params).await;
        assert_eq!(res["ok"], false, "{method} unexpectedly succeeded: {res}");
        res["error"].clone()
    }
}

async fn wait_record(c: &mut Client, agent: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let recs = c.ok("benchmarks.records", json!({"agentId": agent})).await["records"].clone();
        if let Some(r) = recs.as_array().unwrap().first() {
            if pred(r) {
                return r.clone();
            }
        }
        assert!(tokio::time::Instant::now() < deadline, "benchmark record not as expected: {recs}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn benchmarks_collected_from_a_mock_agent_run() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("README.md"), "# demo\n").unwrap();
    let core =
        orkestr_core::start_with(CoreConfig::with_data_dir(dir.path().join("data")), vec![BenchmarksModule::linked()])
            .await
            .unwrap();
    let mut c = Client::connect(&core).await;

    // Empty tables first.
    let empty = c.ok("benchmarks.models", json!({})).await;
    assert_eq!(empty["days"], 30);
    assert_eq!(empty["rows"], json!([]));

    // A custom backend template without quality gates (as in agents_rpc).
    let list = c.ok("templates.list", json!({})).await["templates"].as_array().unwrap().clone();
    let backend = list.iter().find(|t| t["role"] == "Backend").unwrap().clone();
    let exported = c.ok("templates.export", json!({"templateId": backend["id"]})).await;
    let imported = c.ok("templates.import", json!({"json": exported["json"]})).await;
    let tid = imported["template"]["id"].as_str().unwrap().to_owned();
    let mut draft = imported["template"].clone();
    for k in ["id", "source", "createdAt", "updatedAt"] {
        draft.as_object_mut().unwrap().remove(k);
    }
    draft["tools"] = json!(["write_file", "read_file", "submit_result"]);
    draft["qualityGates"] = json!([]);
    draft["worktreePolicy"] = "SharedWorktree".into();
    c.ok("templates.update", json!({"templateId": tid, "template": draft})).await;

    let pid = c
        .ok("projects.create", json!({"name": "Bench", "rootPath": root.to_string_lossy(), "approvalMode": "SemiAuto"}))
        .await["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let providers = c.ok("providers.list", json!({})).await["providers"].as_array().unwrap().clone();
    let mock = providers.iter().find(|p| p["provider"]["kind"] == "Mock").unwrap()["provider"]["id"].clone();
    let spawned = c
        .ok(
            "agents.spawn",
            json!({"projectId": pid, "templateId": tid, "newTask": {"title": "Write a hello file"},
                   "model": {"providerId": mock, "model": "mock-smart"}}),
        )
        .await;
    let aid = spawned["agent"]["id"].as_str().unwrap().to_owned();
    let task_id = spawned["task"]["id"].as_str().unwrap().to_owned();

    let rec = wait_record(&mut c, &aid, |r| r["taskStatus"] == "Completed" && r["outcome"] != "Running").await;
    assert_eq!(rec["outcome"], "Succeeded", "{rec}");
    assert_eq!(rec["firstPass"], true);
    assert_eq!(rec["model"], "mock-smart");
    assert_eq!(rec["role"], "Backend");
    assert_eq!(rec["taskId"], task_id);
    assert!(rec["calls"].as_u64().unwrap() >= 1);
    assert!(rec["durationMs"].is_u64());
    assert_eq!(rec["postMergeBugs"], 0);

    let models = c.ok("benchmarks.models", json!({"projectId": pid})).await["rows"].clone();
    let row = models.as_array().unwrap().iter().find(|r| r["model"] == "mock-smart").expect("mock row").clone();
    assert_eq!(row["executions"], 1);
    assert_eq!(row["finished"], 1);
    assert_eq!(row["firstPassSuccessRate"], 1.0);
    assert!(row["calls"].as_u64().unwrap() >= 1);
    assert_eq!(row["roles"], json!(["Backend"]));
    let by_role = c.ok("benchmarks.models", json!({"role": "Reviewer"})).await["rows"].clone();
    assert!(by_role.as_array().unwrap().iter().all(|r| r["executions"] == 0));

    let agents = c.ok("benchmarks.agents", json!({"projectId": pid})).await["rows"].clone();
    let a = &agents[0];
    assert_eq!(a["templateId"], tid);
    assert_eq!((a["executions"].as_u64(), a["completed"].as_u64(), a["failed"].as_u64()), (Some(1), Some(1), Some(0)));
    assert_eq!(a["firstPassSuccessRate"], 1.0);
    let inst = c.ok("benchmarks.agents", json!({"projectId": pid, "groupBy": "Instance"})).await["rows"].clone();
    assert_eq!(inst[0]["agentId"], aid);

    // A bug filed against the completed task counts as a post-merge bug.
    c.ok("tasks.create", json!({"projectId": pid, "title": "Hello file is empty", "tags": [format!("bug:{task_id}")]}))
        .await;
    let rec = wait_record(&mut c, &aid, |r| r["postMergeBugs"] == 1).await;
    assert_eq!(rec["postMergeBugs"], 1);
    let agents = c.ok("benchmarks.agents", json!({"projectId": pid})).await["rows"].clone();
    assert_eq!(agents[0]["postMergeBugs"], 1);

    // Router statistics: refreshed snapshot answers for the model and its role.
    let stats = core.services.module_service::<BenchmarkStats>().expect("benchmarks running");
    stats.refresh(&core.services.cost).await.unwrap();
    let provider: ProviderId = mock.as_str().unwrap().parse().unwrap();
    let mr = ModelRef { provider_id: provider, model: "mock-smart".into() };
    let h = stats.history(&mr, Some("Backend")).expect("history for mock-smart");
    assert!(h.samples >= 1);
    assert!(h.call_success_rate > 0.0);

    // Filters and validation.
    let none = c.ok("benchmarks.records", json!({"model": "no-such-model"})).await;
    assert_eq!(none["records"], json!([]));
    let bad = c.err("benchmarks.agents", json!({"groupBy": "Nope"})).await;
    assert_eq!(bad["code"], "bad_request");

    // Restart: the cursor survives, nothing is counted twice.
    core.shutdown().await;
    let core =
        orkestr_core::start_with(CoreConfig::with_data_dir(dir.path().join("data")), vec![BenchmarksModule::linked()])
            .await
            .unwrap();
    let mut c = Client::connect(&core).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let rec = wait_record(&mut c, &aid, |r| r["postMergeBugs"] == 1).await;
    assert_eq!(rec["outcome"], "Succeeded", "a late stop notice does not rewrite a finished execution");
    let models = c.ok("benchmarks.models", json!({"projectId": pid})).await["rows"].clone();
    let row = models.as_array().unwrap().iter().find(|r| r["model"] == "mock-smart").unwrap().clone();
    assert_eq!(row["executions"], 1, "replay after restart does not double count");
    core.shutdown().await;
}
