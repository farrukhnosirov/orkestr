//! Supervisor tests on real processes: this test binary re-runs itself as the
//! "backend" (`child_process_helper`, driven by `MODHOST_TEST_CHILD`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use orkestr_module_host::supervisor::{self, LaunchSpec, Outcome, RestartPolicy, SupervisorEvent};
use orkestr_platform::ProcessControl as _;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

const MODE: &str = "MODHOST_TEST_CHILD";

/// Not a real test: the body of the child process.
#[test]
fn child_process_helper() {
    let Ok(mode) = std::env::var(MODE) else { return };
    match mode.as_str() {
        "crash" => std::process::exit(3),
        "sleep" => {
            println!("module {}", std::env::var("ORKESTR_MODULE_ID").unwrap_or_default());
            std::thread::sleep(Duration::from_secs(60));
        }
        "tree" => {
            #[cfg(windows)]
            let child = std::process::Command::new("cmd").args(["/C", "ping -n 60 127.0.0.1 >NUL"]).spawn();
            #[cfg(not(windows))]
            let child = std::process::Command::new("sh").args(["-c", "sleep 60"]).spawn();
            println!("grandchild {}", child.expect("spawn grandchild").id());
            std::thread::sleep(Duration::from_secs(60));
        }
        _ => {}
    }
    std::process::exit(0);
}

fn spec(mode: &str) -> LaunchSpec {
    LaunchSpec {
        program: std::env::current_exe().unwrap(),
        args: ["--exact", "child_process_helper", "--nocapture", "--test-threads=1"].map(String::from).to_vec(),
        cwd: std::env::temp_dir(),
        env: vec![(MODE.into(), mode.into()), ("ORKESTR_MODULE_ID".into(), "acme.test".into())],
        memory_bytes: Some(256 * 1024 * 1024),
    }
}

fn fast() -> RestartPolicy {
    RestartPolicy {
        max_failures: 3,
        base_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(100),
        stable_after: Duration::from_secs(60),
    }
}

fn recorder() -> (Arc<Mutex<Vec<SupervisorEvent>>>, supervisor::EventFn) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    (events, Arc::new(move |e| sink.lock().push(e)))
}

async fn wait_for(events: &Mutex<Vec<SupervisorEvent>>, f: impl Fn(&SupervisorEvent) -> bool) -> SupervisorEvent {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(e) = events.lock().iter().find(|e| f(e)).cloned() {
            return e;
        }
        assert!(Instant::now() < deadline, "timed out; events: {:?}", events.lock());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn crash_loop_is_quarantined_after_three_failures() {
    let (events, on_event) = recorder();
    let outcome = supervisor::run(Box::new(|| Ok(spec("crash"))), fast(), CancellationToken::new(), on_event).await;
    assert!(matches!(outcome, Outcome::Quarantined { ref reason } if reason.contains("3 consecutive")), "{outcome:?}");
    let ev = events.lock();
    let failed: Vec<_> = ev.iter().filter(|e| matches!(e, SupervisorEvent::Failed { .. })).collect();
    assert_eq!(failed.len(), 3);
    assert!(matches!(failed[2], SupervisorEvent::Failed { exit_code: Some(3), consecutive: 3, .. }));
    assert_eq!(ev.iter().filter(|e| matches!(e, SupervisorEvent::Restarting { .. })).count(), 2);
}

#[tokio::test]
async fn spawn_errors_count_as_failures() {
    let (_events, on_event) = recorder();
    let mut bad = spec("crash");
    bad.program = std::env::temp_dir().join("definitely-not-an-orkestr-module.exe");
    let outcome = supervisor::run(Box::new(move || Ok(bad.clone())), fast(), CancellationToken::new(), on_event).await;
    assert!(matches!(outcome, Outcome::Quarantined { ref reason } if reason.contains("cannot start")), "{outcome:?}");
}

#[tokio::test]
async fn stop_kills_the_whole_tree() {
    let (events, on_event) = recorder();
    let cancel = CancellationToken::new();
    let task = tokio::spawn(supervisor::run(Box::new(|| Ok(spec("tree"))), fast(), cancel.clone(), on_event));
    let SupervisorEvent::Started { pid } = wait_for(&events, |e| matches!(e, SupervisorEvent::Started { .. })).await
    else {
        unreachable!()
    };
    let line =
        wait_for(&events, |e| matches!(e, SupervisorEvent::Log { line, .. } if line.contains("grandchild "))).await;
    let SupervisorEvent::Log { line, .. } = line else { unreachable!() };
    // libtest prints "test child_process_helper ... " before the helper's own output.
    let grandchild: u32 = line.rsplit("grandchild ").next().unwrap().trim().parse().unwrap();
    let platform = orkestr_platform::NativeProcessControl;
    assert!(platform.is_alive(pid) && platform.is_alive(grandchild));
    cancel.cancel();
    assert_eq!(tokio::time::timeout(Duration::from_secs(20), task).await.unwrap().unwrap(), Outcome::Stopped);
    let deadline = Instant::now() + Duration::from_secs(10);
    while (platform.is_alive(pid) || platform.is_alive(grandchild)) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!platform.is_alive(pid), "backend survived");
    assert!(!platform.is_alive(grandchild), "grandchild survived");
}

#[tokio::test]
async fn long_run_resets_the_failure_count() {
    let (events, on_event) = recorder();
    let cancel = CancellationToken::new();
    let policy = RestartPolicy { stable_after: Duration::ZERO, ..fast() };
    let starts = Arc::new(Mutex::new(0u32));
    let counter = Arc::clone(&starts);
    let c2 = cancel.clone();
    let task = tokio::spawn(supervisor::run(
        Box::new(move || {
            let mut n = counter.lock();
            *n += 1;
            if *n >= 5 {
                c2.cancel();
            }
            Ok(spec("crash"))
        }),
        policy,
        cancel,
        on_event,
    ));
    let outcome = tokio::time::timeout(Duration::from_secs(30), task).await.unwrap().unwrap();
    assert_eq!(outcome, Outcome::Stopped, "every run counts as stable, so it never quarantines");
    assert!(events
        .lock()
        .iter()
        .all(|e| !matches!(e, SupervisorEvent::Failed { consecutive, .. } if *consecutive > 1)));
}
