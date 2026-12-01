//! Snapshot + rollback scenarios on real temp directories (§25, §63.J).

use std::path::Path;
use std::sync::Arc;

use orkestr_domain::{ProjectId, SnapshotReason, TaskId, TaskSnapshotPhase};
use orkestr_protocol::methods::snapshots::{RollbackAction, SnapshotChangeKind};
use orkestr_snapshots::{CreateSnapshot, ScanOptions, SnapshotError, SnapshotService, WorkspaceRollback};
use orkestr_storage::{Compression, Db, FsObjectStore};

struct Fixture {
    _data: tempfile::TempDir,
    ws: tempfile::TempDir,
    svc: SnapshotService,
    project: ProjectId,
}

async fn fixture() -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open(data.path().join("t.db")).unwrap();
    db.migrate(orkestr_snapshots::snapshot_migrations()).await.unwrap();
    let objects = Arc::new(FsObjectStore::open(data.path().join("objects"), Compression::Zstd { level: 3 }).unwrap());
    let svc = SnapshotService::new(db, objects, None, ScanOptions::default());
    let ws = tempfile::tempdir().unwrap();
    Fixture { _data: data, ws, svc, project: ProjectId::new() }
}

fn write(root: &Path, rel: &str, content: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn read(root: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel)).ok()
}

fn snap_req(f: &Fixture) -> CreateSnapshot {
    CreateSnapshot::manual(f.project, f.ws.path())
}

#[tokio::test]
async fn create_captures_everything_and_dedupes() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "src/main.rs", "fn main() {}");
    write(root, "docs/ü space.md", "# hi");
    write(root, ".gitignore", "*.tmp\n");
    write(root, "scratch.tmp", "ignored");
    write(root, "node_modules/x/index.js", "ignored");
    let s1 = f.svc.create(snap_req(&f)).await.unwrap();
    assert_eq!(s1.file_count, 3);
    assert_eq!(s1.reason, SnapshotReason::Manual);
    assert!(s1.new_bytes.unwrap() > 0);
    let detail = f.svc.detail(s1.id).await.unwrap();
    let paths: Vec<_> = detail.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, vec![".gitignore", "docs/ü space.md", "src/main.rs"]);

    let s2 = f.svc.create(snap_req(&f)).await.unwrap();
    assert_eq!(s2.new_bytes, Some(0), "unchanged content is deduplicated");
    assert_eq!(s1.workspace_id, s2.workspace_id, "same directory → same workspace id");
    let list = f.svc.list(f.project, None, None, 10).await.unwrap();
    assert_eq!(list.iter().map(|s| s.id).collect::<Vec<_>>(), vec![s2.id, s1.id], "newest first");
}

#[tokio::test]
async fn diff_reports_changes_and_contents() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "a.txt", "one\n");
    write(root, "b.txt", "keep\n");
    write(root, "c.txt", "gone\n");
    let s = f.svc.create(snap_req(&f)).await.unwrap();
    write(root, "a.txt", "two\n");
    std::fs::remove_file(root.join("c.txt")).unwrap();
    write(root, "new/d.txt", "new\n");
    let d = f.svc.diff(s.id, Some("a.txt")).await.unwrap();
    let kinds: Vec<_> = d.changes.iter().map(|c| (c.path.as_str(), c.kind)).collect();
    assert_eq!(
        kinds,
        vec![
            ("a.txt", SnapshotChangeKind::Modified),
            ("c.txt", SnapshotChangeKind::Deleted),
            ("new/d.txt", SnapshotChangeKind::Added)
        ]
    );
    let file = d.file.unwrap();
    assert_eq!(file.snapshot.as_deref(), Some("one\n"));
    assert_eq!(file.current.as_deref(), Some("two\n"));
    assert!(!file.binary);
}

#[tokio::test]
async fn workspace_rollback_plan_apply_and_undo() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "a.txt", "original a\n");
    write(root, "dir/b.txt", "original b\n");
    write(root, "same.txt", "same\n");
    let s = f.svc.create(snap_req(&f)).await.unwrap();

    write(root, "a.txt", "changed a\n");
    std::fs::remove_file(root.join("dir/b.txt")).unwrap();
    write(root, "created.txt", "created later\n");

    let plan = f.svc.plan_rollback(s.id, false).await.unwrap();
    let actions: Vec<_> = plan.items.iter().map(|i| (i.path.as_str(), i.action)).collect();
    assert_eq!(
        actions,
        vec![
            ("a.txt", RollbackAction::Restore),
            ("created.txt", RollbackAction::Keep),
            ("dir/b.txt", RollbackAction::Recreate)
        ]
    );
    assert_eq!(read(root, "a.txt").as_deref(), Some("changed a\n"), "planning changes nothing");

    // A stale fingerprint is refused.
    let stale = WorkspaceRollback { expected_fingerprint: Some("nope".into()), ..WorkspaceRollback::default() };
    assert!(matches!(f.svc.rollback_workspace(s.id, stale).await, Err(SnapshotError::Stale(_))));

    let res = f
        .svc
        .rollback_workspace(
            s.id,
            WorkspaceRollback { expected_fingerprint: Some(plan.fingerprint.clone()), ..WorkspaceRollback::default() },
        )
        .await
        .unwrap();
    assert_eq!(res.restored, vec!["a.txt", "dir/b.txt"]);
    assert!(res.deleted.is_empty());
    assert!(res.conflicts.is_empty());
    assert_eq!(read(root, "a.txt").as_deref(), Some("original a\n"));
    assert_eq!(read(root, "dir/b.txt").as_deref(), Some("original b\n"));
    assert_eq!(read(root, "created.txt").as_deref(), Some("created later\n"), "created files kept by default");

    // The safety snapshot can undo the rollback.
    let safety = res.pre_rollback_snapshot_id.expect("safety snapshot");
    assert_eq!(f.svc.get(safety).await.unwrap().reason, SnapshotReason::PreRollback);
    let undo = f
        .svc
        .rollback_workspace(safety, WorkspaceRollback { delete_created: true, ..Default::default() })
        .await
        .unwrap();
    assert!(undo.conflicts.is_empty());
    assert_eq!(read(root, "a.txt").as_deref(), Some("changed a\n"));
    assert!(read(root, "dir/b.txt").is_none(), "file deleted again (it did not exist in the safety snapshot)");
    assert!(!root.join("dir").exists(), "emptied directory pruned");

    // delete_created removes files created after the snapshot.
    let res =
        f.svc.rollback_workspace(s.id, WorkspaceRollback { delete_created: true, ..Default::default() }).await.unwrap();
    assert_eq!(res.deleted, vec!["created.txt"]);
    assert!(read(root, "created.txt").is_none());
    assert_eq!(read(root, "same.txt").as_deref(), Some("same\n"));
}

#[tokio::test]
async fn workspace_rollback_subset_of_paths() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "a.txt", "a\n");
    write(root, "b.txt", "b\n");
    let s = f.svc.create(snap_req(&f)).await.unwrap();
    write(root, "a.txt", "a2\n");
    write(root, "b.txt", "b2\n");
    let res = f
        .svc
        .rollback_workspace(s.id, WorkspaceRollback { paths: Some(vec!["b.txt".into()]), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(res.restored, vec!["b.txt"]);
    assert_eq!(read(root, "a.txt").as_deref(), Some("a2\n"), "unselected path untouched");
    assert_eq!(read(root, "b.txt").as_deref(), Some("b\n"));
}

#[tokio::test]
async fn restore_single_file() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "x/y.txt", "v1\n");
    let s = f.svc.create(snap_req(&f)).await.unwrap();
    write(root, "x/y.txt", "v2\n");
    let res = f.svc.restore_file(s.id, "x/y.txt").await.unwrap();
    assert_eq!(res.restored, vec!["x/y.txt"]);
    assert!(res.pre_rollback_snapshot_id.is_some());
    assert_eq!(read(root, "x/y.txt").as_deref(), Some("v1\n"));
    let again = f.svc.restore_file(s.id, "x/y.txt").await.unwrap();
    assert_eq!(again.unchanged, vec!["x/y.txt"]);
    assert!(again.pre_rollback_snapshot_id.is_none());
    assert!(matches!(f.svc.restore_file(s.id, "nope.txt").await, Err(SnapshotError::NotFound(_))));
    assert!(f.svc.restore_file(s.id, "../escape").await.is_err());
}

async fn task_checkpoint(f: &Fixture, task: TaskId, phase: TaskSnapshotPhase) -> orkestr_domain::WorkspaceSnapshot {
    let mut req = snap_req(f);
    req.reason = SnapshotReason::TaskCheckpoint;
    req.task_id = Some(task);
    req.task_phase = Some(phase);
    f.svc.create(req).await.unwrap()
}

#[tokio::test]
async fn task_rollback_reverts_only_task_changes_and_preserves_unrelated_work() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "task_edit.txt", "before\n");
    write(root, "task_delete.txt", "will be deleted\n");
    write(root, "shared.txt", "base\n");
    write(root, "unrelated.txt", "user base\n");
    let task = TaskId::new();
    task_checkpoint(&f, task, TaskSnapshotPhase::Before).await;

    // The task's work.
    write(root, "task_edit.txt", "after (task)\n");
    std::fs::remove_file(root.join("task_delete.txt")).unwrap();
    write(root, "task_new.txt", "created by task\n");
    write(root, "shared.txt", "task version\n");
    task_checkpoint(&f, task, TaskSnapshotPhase::After).await;

    // Someone else works afterwards.
    write(root, "unrelated.txt", "user edit after task\n");
    write(root, "user_new.txt", "user file\n");
    write(root, "shared.txt", "user changed it again\n");

    // Dry run changes nothing.
    let dry = f.svc.rollback_task(f.project, task, None, None, true).await.unwrap();
    assert!(dry.dry_run);
    assert_eq!(dry.restored, vec!["task_delete.txt", "task_edit.txt"]);
    assert_eq!(dry.deleted, vec!["task_new.txt"]);
    assert_eq!(read(root, "task_edit.txt").as_deref(), Some("after (task)\n"));

    let res = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap();
    assert!(res.pre_rollback_snapshot_id.is_some());
    assert_eq!(res.restored, vec!["task_delete.txt", "task_edit.txt"]);
    assert_eq!(res.deleted, vec!["task_new.txt"]);
    assert_eq!(res.conflicts.len(), 1);
    assert_eq!(res.conflicts[0].path, "shared.txt");

    assert_eq!(read(root, "task_edit.txt").as_deref(), Some("before\n"));
    assert_eq!(read(root, "task_delete.txt").as_deref(), Some("will be deleted\n"));
    assert!(read(root, "task_new.txt").is_none());
    // Never destroy unrelated changes.
    assert_eq!(read(root, "shared.txt").as_deref(), Some("user changed it again\n"));
    assert_eq!(read(root, "unrelated.txt").as_deref(), Some("user edit after task\n"));
    assert_eq!(read(root, "user_new.txt").as_deref(), Some("user file\n"));

    // Second rollback: everything already reverted (shared still conflicts).
    let again = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap();
    assert!(again.restored.is_empty() && again.deleted.is_empty());
    assert_eq!(again.unchanged, vec!["task_delete.txt", "task_edit.txt", "task_new.txt"]);
    assert!(again.pre_rollback_snapshot_id.is_none());
}

async fn checkpoint_in(f: &Fixture, root: &Path, task: TaskId, phase: TaskSnapshotPhase) {
    let mut req = CreateSnapshot::manual(f.project, root);
    req.reason = SnapshotReason::TaskCheckpoint;
    req.task_id = Some(task);
    req.task_phase = Some(phase);
    f.svc.create(req).await.unwrap();
}

/// A Self-Healing fix attempt runs in a new worktree branched from the first
/// attempt: Rollback Task spans both and still spares unrelated work.
#[tokio::test]
async fn task_rollback_spans_the_workspaces_of_its_attempts() {
    let f = fixture().await;
    let first = f.ws.path();
    write(first, "money.txt", "base\n");
    write(first, "gap.txt", "base\n");
    write(first, "unrelated.txt", "user base\n");
    let task = TaskId::new();
    checkpoint_in(&f, first, task, TaskSnapshotPhase::Before).await;
    write(first, "money.txt", "task v1\n");
    write(first, "refactor.txt", "attempt 1\n");
    write(first, "gap.txt", "task v1\n");
    checkpoint_in(&f, first, task, TaskSnapshotPhase::After).await;

    // The fix attempt's worktree: the first attempt's result, plus a change
    // that came from elsewhere (not the task), and gap.txt changed in between.
    let second = tempfile::tempdir().unwrap();
    let second = second.path();
    for p in ["refactor.txt", "unrelated.txt"] {
        write(second, p, &read(first, p).unwrap());
    }
    // A git checkout with core.autocrlf rewrites line endings.
    write(second, "money.txt", "task v1\r\n");
    write(second, "gap.txt", "changed by someone else\n");
    write(second, "from_main.txt", "merged from main\n");
    checkpoint_in(&f, second, task, TaskSnapshotPhase::Before).await;
    write(second, "refactor.txt", "attempt 2\n");
    write(second, "tests.txt", "fix attempt test\n");
    checkpoint_in(&f, second, task, TaskSnapshotPhase::After).await;
    // The user keeps working in the fix worktree.
    write(second, "unrelated.txt", "user edit after the task\n");

    let segs = f.svc.task_segments(f.project, task, None, None).await.unwrap();
    assert_eq!(segs.len(), 2);
    let res = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap();
    assert_eq!(res.restored, vec!["money.txt"]);
    assert_eq!(res.deleted, vec!["refactor.txt", "tests.txt"]);
    assert_eq!(res.conflicts.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), vec!["gap.txt"]);
    assert_eq!(read(second, "money.txt").as_deref(), Some("base\n"));
    assert!(read(second, "refactor.txt").is_none() && read(second, "tests.txt").is_none());
    assert_eq!(read(second, "gap.txt").as_deref(), Some("changed by someone else\n"));
    assert_eq!(read(second, "from_main.txt").as_deref(), Some("merged from main\n"));
    assert_eq!(read(second, "unrelated.txt").as_deref(), Some("user edit after the task\n"));
    // The first attempt's worktree is not written.
    assert_eq!(read(first, "refactor.txt").as_deref(), Some("attempt 1\n"));
}

#[tokio::test]
async fn task_rollback_requires_a_pair() {
    let f = fixture().await;
    write(f.ws.path(), "a.txt", "a");
    let task = TaskId::new();
    let err = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap_err();
    assert!(matches!(err, SnapshotError::NotFound(_)));
    task_checkpoint(&f, task, TaskSnapshotPhase::Before).await;
    let err = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap_err();
    assert!(matches!(err, SnapshotError::NotFound(_)), "{err}");
}

#[tokio::test]
async fn delete_snapshot() {
    let f = fixture().await;
    write(f.ws.path(), "a.txt", "a");
    let s = f.svc.create(snap_req(&f)).await.unwrap();
    f.svc.delete(s.id).await.unwrap();
    assert!(matches!(f.svc.get(s.id).await, Err(SnapshotError::NotFound(_))));
    assert!(matches!(f.svc.delete(s.id).await, Err(SnapshotError::NotFound(_))));
}

/// Agents A and B (and the user) work in parallel in one shared checkout:
/// rolling back A reverts only A's own files, never B's or the user's work
/// that happened between A's checkpoints.
#[tokio::test]
async fn task_rollback_in_a_shared_workspace_spares_other_writers() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "src/a.ts", "a base\n");
    write(root, "src/b.ts", "b base\n");
    write(root, "README.md", "# readme\n");
    let task_a = TaskId::new();
    task_checkpoint(&f, task_a, TaskSnapshotPhase::Before).await;

    // A's own work.
    write(root, "src/a.ts", "a by agent A\n");
    write(root, "src/new_a/one.ts", "created by A\n");
    // Meanwhile agent B and the user change other files.
    write(root, "src/b.ts", "b by agent B\n");
    write(root, "README.md", "# readme\nuser edit\n");
    write(root, "notes.txt", "user file\n");

    let mut req = snap_req(&f);
    req.reason = SnapshotReason::TaskCheckpoint;
    req.task_id = Some(task_a);
    req.task_phase = Some(TaskSnapshotPhase::After);
    // Recorded paths may come in any shape (`./`, backslashes, directories).
    let a_files = vec!["./src/a.ts".to_owned(), "src\\new_a".to_owned()];
    f.svc.create_with_task_files(req, &a_files).await.unwrap();

    let dry = f.svc.rollback_task(f.project, task_a, None, None, true).await.unwrap();
    assert_eq!(dry.restored, vec!["src/a.ts"]);
    assert_eq!(dry.conflicts.len(), 3);

    let res = f.svc.rollback_task(f.project, task_a, None, None, false).await.unwrap();
    assert_eq!(res.restored, vec!["src/a.ts"]);
    assert_eq!(res.deleted, vec!["src/new_a/one.ts"]);
    let conflicts: Vec<_> = res.conflicts.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(conflicts, vec!["README.md", "notes.txt", "src/b.ts"], "others' changes reported, not reverted");
    assert_eq!(read(root, "src/a.ts").as_deref(), Some("a base\n"));
    assert!(read(root, "src/new_a/one.ts").is_none());
    assert_eq!(read(root, "src/b.ts").as_deref(), Some("b by agent B\n"));
    assert_eq!(read(root, "README.md").as_deref(), Some("# readme\nuser edit\n"));
    assert_eq!(read(root, "notes.txt").as_deref(), Some("user file\n"));
}

/// Two attempts of one task in a shared workspace: each after-checkpoint
/// records only that attempt's files; rolling the task back reverts both.
#[tokio::test]
async fn task_rollback_in_a_shared_workspace_reverts_every_attempt() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "first.txt", "first base\n");
    write(root, "second.txt", "second base\n");
    let task = TaskId::new();
    task_checkpoint(&f, task, TaskSnapshotPhase::Before).await;
    let after = |files: Vec<String>| {
        let mut req = snap_req(&f);
        req.reason = SnapshotReason::TaskCheckpoint;
        req.task_id = Some(task);
        req.task_phase = Some(TaskSnapshotPhase::After);
        (req, files)
    };
    // Attempt 1 edits first.txt.
    write(root, "first.txt", "first by attempt 1\n");
    let (req, files) = after(vec!["first.txt".into()]);
    f.svc.create_with_task_files(req, &files).await.unwrap();
    // Attempt 2 (a retry in the same folder) edits second.txt.
    task_checkpoint(&f, task, TaskSnapshotPhase::Before).await;
    write(root, "second.txt", "second by attempt 2\n");
    let (req, files) = after(vec!["second.txt".into()]);
    f.svc.create_with_task_files(req, &files).await.unwrap();

    let res = f.svc.rollback_task(f.project, task, None, None, false).await.unwrap();
    assert!(res.conflicts.is_empty(), "{:?}", res.conflicts);
    assert_eq!(res.restored, vec!["first.txt", "second.txt"]);
    assert_eq!(read(root, "first.txt").as_deref(), Some("first base\n"));
    assert_eq!(read(root, "second.txt").as_deref(), Some("second base\n"));
}

/// A file that existed but was ignored (or excluded) at the before-checkpoint
/// is captured once the task edits `.gitignore`: rolling back must not
/// delete it — neither task rollback nor workspace rollback with
/// "delete created files".
#[tokio::test]
async fn rollback_does_not_delete_files_uncaptured_at_the_snapshot() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, ".gitignore", "dist/\n*.log\n");
    write(root, "dist/bundle.js", "built earlier\n");
    write(root, "pkg/.gitignore", "gen/\n");
    write(root, "pkg/gen/out.txt", "generated earlier\n");
    write(root, "big.bin", &"x".repeat(64));
    let task = TaskId::new();
    // A tiny per-file limit makes big.bin "excluded" at the before-checkpoint.
    let data = tempfile::tempdir().unwrap();
    let db = Db::open(data.path().join("t.db")).unwrap();
    db.migrate(orkestr_snapshots::snapshot_migrations()).await.unwrap();
    let objects = Arc::new(FsObjectStore::open(data.path().join("objects"), Compression::None).unwrap());
    let small = SnapshotService::new(
        db.clone(),
        objects.clone(),
        None,
        ScanOptions { max_file_bytes: 32, ..Default::default() },
    );
    let svc = SnapshotService::new(db, objects, None, ScanOptions::default());
    let mut req = snap_req(&f);
    req.reason = SnapshotReason::TaskCheckpoint;
    req.task_id = Some(task);
    req.task_phase = Some(TaskSnapshotPhase::Before);
    let before = small.create(req.clone()).await.unwrap();

    // The task un-ignores dist/ and pkg/gen/ and creates a file of its own.
    write(root, ".gitignore", "*.log\n");
    write(root, "pkg/.gitignore", "# nothing\n");
    write(root, "src/new.ts", "created by the task\n");
    req.task_phase = Some(TaskSnapshotPhase::After);
    svc.create(req).await.unwrap();

    let res = svc.rollback_task(f.project, task, None, None, false).await.unwrap();
    assert_eq!(res.restored, vec![".gitignore", "pkg/.gitignore"]);
    assert_eq!(res.deleted, vec!["src/new.ts"], "a verifiably new file is deleted");
    let conflicts: Vec<_> = res.conflicts.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(conflicts, vec!["big.bin", "dist/bundle.js", "pkg/gen/out.txt"]);
    assert_eq!(read(root, "dist/bundle.js").as_deref(), Some("built earlier\n"));
    assert_eq!(read(root, "pkg/gen/out.txt").as_deref(), Some("generated earlier\n"));
    assert!(read(root, "big.bin").is_some());
    assert!(read(root, "src/new.ts").is_none());

    // Workspace rollback with "delete created files" keeps them as well.
    write(root, ".gitignore", "*.log\n");
    write(root, "pkg/.gitignore", "# nothing\n");
    write(root, "fresh.txt", "new\n");
    let plan = svc.plan_rollback(before.id, true).await.unwrap();
    let action = |p: &str| plan.items.iter().find(|i| i.path == p).map(|i| i.action);
    assert_eq!(action("dist/bundle.js"), Some(RollbackAction::Keep));
    assert_eq!(action("pkg/gen/out.txt"), Some(RollbackAction::Keep));
    assert_eq!(action("big.bin"), Some(RollbackAction::Keep));
    assert_eq!(action("fresh.txt"), Some(RollbackAction::Delete));
    let res = svc
        .rollback_workspace(before.id, WorkspaceRollback { delete_created: true, ..Default::default() })
        .await
        .unwrap();
    assert_eq!(res.deleted, vec!["fresh.txt"]);
    assert_eq!(read(root, "dist/bundle.js").as_deref(), Some("built earlier\n"));
    assert_eq!(read(root, "pkg/gen/out.txt").as_deref(), Some("generated earlier\n"));
    assert!(read(root, "big.bin").is_some());
}

/// Holds `path` so that nobody else can read it (Windows sharing violation /
/// Unix permission denied). `None` when reading still works (e.g. as root).
#[cfg(windows)]
fn lock_unreadable(path: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(path).unwrap();
    std::fs::read(path).is_err().then_some(f)
}

#[cfg(unix)]
fn lock_unreadable(path: &Path) -> Option<std::fs::File> {
    use std::os::unix::fs::PermissionsExt;
    let f = std::fs::File::open(path).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::read(path).is_err().then_some(f)
}

/// One locked file must not make diff / rollback planning fail for the whole
/// workspace; it is kept untouched and reported instead.
#[tokio::test]
async fn an_unreadable_file_does_not_break_diff_and_rollback() {
    let f = fixture().await;
    let root = f.ws.path();
    write(root, "a.txt", "a1\n");
    write(root, "locked.txt", "v1\n");
    let s = f.svc.create(snap_req(&f)).await.unwrap();
    write(root, "a.txt", "a2\n");
    write(root, "locked.txt", "v2\n");
    let Some(guard) = lock_unreadable(&root.join("locked.txt")) else { return };

    let d = f.svc.diff(s.id, None).await;
    let plan = f.svc.plan_rollback(s.id, true).await;
    let res = f.svc.rollback_workspace(s.id, WorkspaceRollback { delete_created: true, ..Default::default() }).await;
    drop(guard);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join("locked.txt"), std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    let kinds: Vec<_> = d.unwrap().changes.iter().map(|c| (c.path.clone(), c.kind)).collect();
    assert_eq!(kinds, vec![("a.txt".to_owned(), SnapshotChangeKind::Modified)], "locked file is not 'deleted'");
    let actions: Vec<_> = plan.unwrap().items.iter().map(|i| (i.path.clone(), i.action)).collect();
    assert_eq!(
        actions,
        vec![("a.txt".to_owned(), RollbackAction::Restore), ("locked.txt".to_owned(), RollbackAction::Keep)]
    );
    let res = res.unwrap();
    assert_eq!(res.restored, vec!["a.txt"]);
    assert!(res.deleted.is_empty());
    assert_eq!(read(root, "a.txt").as_deref(), Some("a1\n"));
    assert_eq!(read(root, "locked.txt").as_deref(), Some("v2\n"), "locked file untouched");
}
