//! Fast start (Orkestr 2.0): the core serves `/health` and its own methods
//! at once while the enabled modules start in the background; a module
//! reports `starting` until it is up, a call of a starting module waits for
//! it, dependents start after their requirements.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use orkestr_core::{CoreConfig, ModuleCtx, ModulesOverride};
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

orkestr_protocol::rpc_method!(
    /// A method of the slow probe module (`voice` area).
    SlowStatus, "voice.status", Empty, Empty
);

/// How long the probe's start takes.
const SLOW: Duration = Duration::from_secs(3);

/// Order in which probe starts began / ended (`+id` / `-id`).
type Log = Arc<Mutex<Vec<String>>>;

/// A module whose start takes [`SLOW`].
struct SlowProbe {
    id: &'static str,
    delay: Duration,
    log: Log,
}

#[async_trait::async_trait]
impl orkestr_core::Module for SlowProbe {
    fn id(&self) -> &'static str {
        self.id
    }
    fn register_rpc(&self, router: &mut orkestr_core::rpc::RpcRouter) {
        if self.id == "voice" {
            router.method::<SlowStatus, _, _>(|_ctx, _p: Empty| async { Ok(Empty {}) });
        }
    }
    fn methods(&self) -> Vec<ModuleMethod> {
        if self.id == "voice" {
            vec![ModuleMethod::of::<SlowStatus>(MethodPolicy::read())]
        } else {
            Vec::new()
        }
    }
    async fn start(&self, _ctx: &ModuleCtx) -> Result<u64, String> {
        self.log.lock().push(format!("+{}", self.id));
        tokio::time::sleep(self.delay).await;
        self.log.lock().push(format!("-{}", self.id));
        Ok(0)
    }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn call(ws: &mut Ws, id: &str, method: &str) -> Value {
    let frame = json!({"type": "req", "id": id, "method": method, "params": {}});
    ws.send(Message::Text(frame.to_string().into())).await.unwrap();
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(30), ws.next()).await.expect("timeout").unwrap().unwrap();
        if let Message::Text(t) = msg {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["type"] == "res" && v["id"] == id {
                return v;
            }
        }
    }
}

fn state(list: &Value, id: &str) -> String {
    list["result"]["modules"].as_array().unwrap().iter().find(|m| m["id"] == id).unwrap()["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_core_answers_while_slow_modules_start() {
    let dir = tempfile::tempdir().unwrap();
    let log: Log = Arc::default();
    let probe = |id, delay| Arc::new(SlowProbe { id, delay, log: Arc::clone(&log) }) as Arc<dyn orkestr_core::Module>;
    // `sync` requires `remote`: it starts only after `remote` is up
    let linked = vec![probe("voice", SLOW), probe("remote", Duration::from_millis(500)), probe("sync", Duration::ZERO)];
    let config = CoreConfig {
        modules_override: Some(ModulesOverride::Only(vec!["voice".into(), "sync".into()])),
        wait_for_modules: false,
        ..CoreConfig::for_tests(dir.path())
    };
    let began = Instant::now();
    let core = orkestr_core::start_with(config, linked).await.unwrap();
    assert!(began.elapsed() < SLOW, "start waited for the slow module: {:?}", began.elapsed());
    assert!(core.services.modules.is_starting("voice"));

    // `/health` answers at once
    let t = Instant::now();
    let health = reqwest_like_get(&format!("{}/health", core.http_url)).await;
    assert!(health.contains("ok") || health.contains("status"), "{health}");
    assert!(t.elapsed() < Duration::from_secs(2), "/health took {:?}", t.elapsed());

    let (mut ws, _) = tokio_tungstenite::connect_async(core.url.as_str()).await.unwrap();
    ws.send(Message::Text(json!({"type": "auth", "token": core.token}).to_string().into())).await.unwrap();
    let _ = ws.next().await;
    // core methods answer while the module starts; it reports `starting`
    let t = Instant::now();
    assert_eq!(call(&mut ws, "1", "projects.list").await["ok"], true);
    let list = call(&mut ws, "2", "modules.list").await;
    assert!(t.elapsed() < Duration::from_secs(2), "core methods took {:?}", t.elapsed());
    assert_eq!(state(&list, "voice"), "starting");
    // a call of the starting module waits for it, then succeeds
    let res = call(&mut ws, "3", "voice.status").await;
    assert_eq!(res["ok"], true, "{res}");
    assert!(began.elapsed() >= SLOW);
    assert!(core.modules_ready(Duration::from_secs(30)).await);
    let list = call(&mut ws, "4", "modules.list").await;
    for id in ["voice", "remote", "sync"] {
        assert_eq!(state(&list, id), "running", "{id}");
    }
    // modules start concurrently; a dependent after its requirement
    let log = log.lock().clone();
    let pos = |e: &str| log.iter().position(|x| x == e).unwrap_or_else(|| panic!("{e} in {log:?}"));
    assert!(pos("+remote") < pos("-voice"), "remote waited for voice: {log:?}");
    assert!(pos("-remote") < pos("+sync"), "sync started before remote was up: {log:?}");
    core.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_configs_wait_for_the_modules() {
    let dir = tempfile::tempdir().unwrap();
    let log: Log = Arc::default();
    let slow =
        Arc::new(SlowProbe { id: "voice", delay: Duration::from_millis(300), log }) as Arc<dyn orkestr_core::Module>;
    let config = CoreConfig {
        modules_override: Some(ModulesOverride::Only(vec!["voice".into()])),
        ..CoreConfig::for_tests(dir.path())
    };
    let core = orkestr_core::start_with(config, vec![slow]).await.unwrap();
    assert!(core.services.modules.is_active("voice"));
    assert!(!core.services.modules.is_starting("voice"));
    core.shutdown().await;
}

/// Minimal HTTP/1.1 GET over a TCP stream (no HTTP client in the core's dev-deps).
async fn reqwest_like_get(url: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let mut s = tokio::net::TcpStream::connect(host).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out)).await.expect("timeout").unwrap();
    out
}
