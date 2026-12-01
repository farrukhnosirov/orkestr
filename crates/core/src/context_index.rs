//! Keeps the Context Optimizer's file-index cache
//! ([`orkestr_context::global_cache`], §20) in step with the workspace.
//!
//! Core work (the agent runtime and `context.*` read the cache): on
//! `FileChanged` the changed paths are invalidated for the project root and,
//! for agent changes, the task's worktree; `ProjectUpdated` drops the
//! project's index. The task listens on the in-process bus
//! ([`orkestr_events::EventBus::subscribe_internal_all`], not counted as a
//! client); when it falls behind it clears the whole cache. (Before Orkestr
//! 2.0 stage 3 this ran inside the benchmark collector, so turning the
//! `benchmarks` module off left the cache stale.)

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use orkestr_domain::ProjectId;
use orkestr_events::Received;
use orkestr_protocol::event::EventKind;
use orkestr_protocol::Event;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::services::Services;

struct Invalidator {
    services: Arc<Services>,
    roots: HashMap<ProjectId, Option<PathBuf>>,
}

impl Invalidator {
    async fn project_root(&mut self, id: ProjectId) -> Option<PathBuf> {
        if let Some(r) = self.roots.get(&id) {
            return r.clone();
        }
        let root = self.services.projects.get(id).await.ok().flatten().and_then(|p| p.root_path).map(PathBuf::from);
        self.roots.insert(id, root.clone());
        root
    }

    async fn on_event(&mut self, ev: &Event) {
        match &ev.kind {
            EventKind::FileChanged(p) => {
                let mut roots: Vec<PathBuf> = Vec::new();
                if let Some(pid) = ev.project_id {
                    if let Some(r) = self.project_root(pid).await {
                        roots.push(r);
                    }
                }
                if let (Some(_), Some(task)) = (ev.agent_id, ev.task_id) {
                    if let Ok(t) = self.services.tasks.get(task).await {
                        if let Some(w) = t.worktree {
                            roots.push(PathBuf::from(w.path));
                        }
                    }
                }
                let cache = orkestr_context::global_cache();
                for root in &roots {
                    cache.invalidate_path(root, &p.path);
                    if let Some(old) = &p.old_path {
                        cache.invalidate_path(root, old);
                    }
                }
            }
            EventKind::ProjectUpdated(p) => {
                self.roots.remove(&p.project.id);
                if let Some(r) = &p.project.root_path {
                    orkestr_context::global_cache().invalidate_root(Path::new(r));
                }
            }
            _ => {}
        }
    }
}

/// Starts the invalidation task (ends with `shutdown`).
pub fn spawn(services: Arc<Services>, shutdown: CancellationToken) -> JoinHandle<()> {
    let mut sub = services.events.subscribe_internal_all();
    let mut inv = Invalidator { services, roots: HashMap::new() };
    tokio::spawn(async move {
        loop {
            let rcv = tokio::select! {
                () = shutdown.cancelled() => break,
                r = sub.recv() => match r { Some(r) => r, None => break },
            };
            match rcv {
                Received::Event(ev) => inv.on_event(&ev).await,
                Received::Lagged(n) => {
                    tracing::debug!(dropped = n, "context index invalidation fell behind; clearing the cache");
                    inv.roots.clear();
                    orkestr_context::global_cache().clear();
                }
            }
        }
    })
}
