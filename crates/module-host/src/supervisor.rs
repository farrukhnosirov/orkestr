//! Supervision of one backend process.
//!
//! [`run`] starts the process from a fresh [`LaunchSpec`] (so every start gets
//! a new scoped token), restarts it after an unexpected exit with exponential
//! backoff, and gives up after [`RestartPolicy::max_failures`] consecutive
//! failures (exit or spawn error) → [`Outcome::Quarantined`]. A run that
//! lasted at least [`RestartPolicy::stable_after`] resets the failure count.
//!
//! Containment: the child gets no console window and its own process group;
//! on Windows it is put into a Job Object ([`orkestr_platform::job`]) with
//! kill-on-close and the memory cap, so stopping (or the core exiting) ends
//! the whole tree. Elsewhere the process group is killed. The environment is
//! the core's minus every `ORKESTR_*` variable, plus the module variables.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use orkestr_platform::job::{JobLimits, ProcessJob};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::error::ModuleResult;

/// Max bytes of one captured log line.
pub const MAX_LOG_LINE: usize = 4096;

/// What to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    /// Resolved program.
    pub program: PathBuf,
    /// Arguments.
    pub args: Vec<String>,
    /// Working directory.
    pub cwd: PathBuf,
    /// Extra environment (`ORKESTR_MODULE_*`).
    pub env: Vec<(String, String)>,
    /// Memory cap of the tree (Windows).
    pub memory_bytes: Option<u64>,
}

/// Restart behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestartPolicy {
    /// Consecutive failures before quarantine.
    pub max_failures: u32,
    /// First restart delay (doubled per consecutive failure).
    pub base_backoff: Duration,
    /// Max restart delay.
    pub max_backoff: Duration,
    /// A run at least this long resets the failure count.
    pub stable_after: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            max_failures: 3,
            base_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(30),
            stable_after: Duration::from_secs(60),
        }
    }
}

impl RestartPolicy {
    /// Delay before restart number `failures` (1-based).
    #[must_use]
    pub fn backoff(&self, failures: u32) -> Duration {
        let factor = 1u32.checked_shl(failures.saturating_sub(1)).unwrap_or(u32::MAX);
        self.base_backoff.saturating_mul(factor).min(self.max_backoff)
    }
}

/// Output stream of a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum LogStream {
    /// stdout.
    Stdout,
    /// stderr.
    Stderr,
}

/// Progress reported while supervising.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorEvent {
    /// The process is running.
    Started {
        /// Pid.
        pid: u32,
    },
    /// The process ended (or could not start) unexpectedly.
    Failed {
        /// Exit code (`None` = killed / spawn error).
        exit_code: Option<i32>,
        /// Consecutive failures so far.
        consecutive: u32,
        /// Description.
        error: String,
    },
    /// Restart scheduled.
    Restarting {
        /// Delay.
        after: Duration,
    },
    /// One output line.
    Log {
        /// Stream.
        stream: LogStream,
        /// Text (truncated to [`MAX_LOG_LINE`]).
        line: String,
    },
}

/// How supervision ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Stopped on request.
    Stopped,
    /// Too many consecutive failures.
    Quarantined {
        /// Last error.
        reason: String,
    },
}

/// Receives [`SupervisorEvent`]s (called from the supervisor task; keep it cheap).
pub type EventFn = Arc<dyn Fn(SupervisorEvent) + Send + Sync>;
/// Produces the spec of the next start.
pub type SpecFn = Box<dyn FnMut() -> ModuleResult<LaunchSpec> + Send>;

fn spawn_lines<R: AsyncRead + Unpin + Send + 'static>(stream: Option<R>, which: LogStream, on_event: EventFn) {
    let Some(stream) = stream else { return };
    tokio::spawn(async move {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            // Bounded read: at most MAX_LOG_LINE bytes per line are kept.
            match (&mut reader).take(MAX_LOG_LINE as u64 * 4).read_until(b'\n', &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&buf);
                    let mut line: String = text.trim_end_matches(['\r', '\n']).to_owned();
                    if line.len() > MAX_LOG_LINE {
                        let mut cut = MAX_LOG_LINE;
                        while !line.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        line.truncate(cut);
                    }
                    on_event(SupervisorEvent::Log { stream: which, line });
                }
            }
        }
    });
}

fn command(spec: &LaunchSpec) -> tokio::process::Command {
    let mut cmd = orkestr_platform::process::stdio_command(&spec.program, &spec.args);
    cmd.stdin(Stdio::null()).current_dir(&spec.cwd);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_ascii_uppercase().starts_with("ORKESTR_") {
            cmd.env_remove(&key);
        }
    }
    cmd.envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    cmd
}

async fn kill(child: &mut tokio::process::Child, job: Option<&ProcessJob>) {
    if let Some(job) = job {
        if let Err(e) = job.terminate() {
            tracing::debug!(error = %e, "could not terminate the module job");
        }
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        use orkestr_platform::ProcessControl as _;
        let _ = tokio::task::spawn_blocking(move || orkestr_platform::NativeProcessControl.kill_tree(pid)).await;
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
}

/// Supervises one backend until `cancel` fires or it is quarantined.
pub async fn run(mut spec: SpecFn, policy: RestartPolicy, cancel: CancellationToken, on_event: EventFn) -> Outcome {
    let mut failures: u32 = 0;
    loop {
        if cancel.is_cancelled() {
            return Outcome::Stopped;
        }
        let started = Instant::now();
        let result: Result<(Option<i32>, String), String> = match spec() {
            Err(e) => Err(e.to_string()),
            Ok(s) => match command(&s).spawn() {
                Err(e) => Err(format!("cannot start `{}`: {e}", s.program.display())),
                Ok(mut child) => {
                    let job = match ProcessJob::new(JobLimits { memory_bytes: s.memory_bytes }) {
                        Ok(job) => Some(job),
                        Err(e) => {
                            tracing::warn!(error = %e, "module job object unavailable");
                            None
                        }
                    };
                    let pid = child.id().unwrap_or_default();
                    if let Some(job) = &job {
                        if let Err(e) = job.assign(pid) {
                            tracing::warn!(error = %e, pid, "could not put the module process into its job");
                        }
                    }
                    spawn_lines(child.stdout.take(), LogStream::Stdout, Arc::clone(&on_event));
                    spawn_lines(child.stderr.take(), LogStream::Stderr, Arc::clone(&on_event));
                    on_event(SupervisorEvent::Started { pid });
                    tokio::select! {
                        () = cancel.cancelled() => {
                            kill(&mut child, job.as_ref()).await;
                            return Outcome::Stopped;
                        }
                        status = child.wait() => {
                            // Leftover children of a crashed backend die with the job.
                            if let Some(job) = &job {
                                let _ = job.terminate();
                            }
                            match status {
                                Ok(st) => Ok((st.code(), format!("backend exited ({st})"))),
                                Err(e) => Err(format!("wait failed: {e}")),
                            }
                        }
                    }
                }
            },
        };
        if started.elapsed() >= policy.stable_after {
            failures = 0;
        }
        failures += 1;
        let (exit_code, error) = match result {
            Ok((code, msg)) => (code, msg),
            Err(msg) => (None, msg),
        };
        on_event(SupervisorEvent::Failed { exit_code, consecutive: failures, error: error.clone() });
        if failures >= policy.max_failures {
            return Outcome::Quarantined { reason: format!("{failures} consecutive failures; last: {error}") };
        }
        let after = policy.backoff(failures);
        on_event(SupervisorEvent::Restarting { after });
        tokio::select! {
            () = cancel.cancelled() => return Outcome::Stopped,
            () = tokio::time::sleep(after) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let p = RestartPolicy::default();
        assert_eq!(p.backoff(1), Duration::from_secs(1));
        assert_eq!(p.backoff(2), Duration::from_secs(2));
        assert_eq!(p.backoff(3), Duration::from_secs(4));
        assert_eq!(p.backoff(40), Duration::from_secs(30));
    }
}
