import type { Task, TaskAttempt, TaskHistoryEntry, TaskPriority, TaskStatus } from "@orkestr/protocol";
import { Button, IconButton, Spinner } from "@orkestr/ui";
import { clsx } from "clsx";
import { Check, Coins, FileCode2, GitFork, History, Plus, RotateCcw, Trash2, Undo2, X } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";

import { PipelineSection } from "../../features/pipeline";
import { QualitySection } from "../../features/quality";
import { ReviewsSection } from "../../features/reviews/ReviewsSection";
import { TaskRollbackDialog, canRollbackTask } from "../../features/rollback";
import { t as translate, useFormat, useT } from "../../i18n";
import { taskReason } from "../../lib/coreText";
import { useConfirm } from "../confirm";
import { ContextPreview } from "./ContextPreview";
import { errorMessage, taskActions } from "./data";
import { isFinalByHand, PRIORITIES, TRANSITIONS, shortId, statusColor } from "./model";
import { PriorityChip, StatusBadge } from "./parts";
import { useTasksUi } from "./store";

const DANGER: ReadonlySet<TaskStatus> = new Set<TaskStatus>(["Cancelled", "Failed", "Interrupted"]);

function actorLabel(h: TaskHistoryEntry): string {
  if (h.actor.type === "Agent") return translate("tasks:actor.Agent", { id: shortId(h.actor.id) });
  return translate(`tasks:actor.${h.actor.type}`);
}

function useHistory(taskId: string, version: number) {
  const [entries, setEntries] = useState<TaskHistoryEntry[] | null>(null);
  const [executions, setExecutions] = useState<TaskAttempt[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    taskActions
      .history(taskId)
      .then((r) => {
        if (cancelled) return;
        setEntries(r.entries);
        setExecutions(r.executions);
        setError(null);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(errorMessage(e));
      });
    return () => {
      cancelled = true;
    };
  }, [taskId, version]);
  return { entries, executions, error };
}

export function TaskDrawer({ task, tasks }: { task: Task; tasks: Task[] }) {
  const { t } = useT(["tasks", "common", "git"]);
  const fmt = useFormat();
  const statusLabel = (s: TaskStatus) => t(`common:status.task.${s}`);
  const select = useTasksUi((s) => s.select);
  const toast = useTasksUi((s) => s.toast);
  const [busy, setBusy] = useState<string | null>(null);
  const [title, setTitle] = useState(task.title);
  const [description, setDescription] = useState(task.description);
  const [newCriterion, setNewCriterion] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [depPick, setDepPick] = useState("");
  const [rollbackOpen, setRollbackOpen] = useState(false);
  const rollbackRequest = useTasksUi((s) => s.rollbackRequest);
  const requestRollback = useTasksUi((s) => s.requestRollback);
  const history = useHistory(task.id, task.version);
  const closeRef = useRef<HTMLButtonElement>(null);

  const { confirm, dialog } = useConfirm();
  // Local edits follow the task: another task resets them; a remote change
  // replaces a field only if the user has not edited it (typing is kept).
  const titleRef = useRef(title);
  titleRef.current = title;
  const descriptionRef = useRef(description);
  descriptionRef.current = description;
  const remote = useRef({ id: task.id, title: task.title, description: task.description });
  useEffect(() => {
    const prev = remote.current;
    remote.current = { id: task.id, title: task.title, description: task.description };
    if (prev.id !== task.id) {
      setTitle(task.title);
      setDescription(task.description);
      return;
    }
    if (titleRef.current === prev.title) setTitle(task.title);
    if (descriptionRef.current === prev.description) setDescription(task.description);
  }, [task.id, task.title, task.description]);
  useEffect(() => {
    setConfirmDelete(false);
    setDepPick("");
    setRollbackOpen(false);
    closeRef.current?.focus();
  }, [task.id]);
  // "Roll Back Selected Task" command.
  useEffect(() => {
    if (rollbackRequest !== task.id) return;
    requestRollback(null);
    setRollbackOpen(true);
  }, [rollbackRequest, task.id, requestRollback]);

  const run = async (key: string, fn: () => Promise<unknown>, success?: string) => {
    setBusy(key);
    try {
      await fn();
      if (success) toast("success", success);
    } catch (e) {
      toast("danger", errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  const saveTitle = () => {
    const next = titleRef.current.trim();
    if (!next || next === task.title) {
      setTitle(task.title);
      return;
    }
    void run("title", () => taskActions.update(task.id, { title: next }));
  };
  const saveDescription = () => {
    const next = descriptionRef.current;
    if (next !== task.description) void run("description", () => taskActions.update(task.id, { description: next }));
  };
  // The criteria list is replaced as a whole: send the version it was edited
  // from, so a concurrent change (agent ticking a criterion) is not
  // overwritten — the core answers `conflict` and the fresh task arrives.
  const setCriteria = (criteria: Task["acceptanceCriteria"]) => {
    if (busy !== null) return;
    void run("criteria", () => taskActions.update(task.id, { acceptanceCriteria: criteria }, task.version));
  };
  const transition = async (to: TaskStatus) => {
    if (
      isFinalByHand(to) &&
      !(await confirm({
        title: t(`confirmFinal.${to}.title`, { title: task.title }),
        message: t(`confirmFinal.${to}.message`),
        confirmLabel: t(`actions.${to}`),
        cancelLabel: t("drawer.keep"),
        tone: to === "Completed" ? "warning" : "danger",
      }))
    ) {
      return;
    }
    await run(`t:${to}`, () => taskActions.transition(task.id, to));
  };
  /** Closing keeps what was typed: pending title / description edits are saved first. */
  const close = (keepTitle = true) => {
    if (keepTitle) saveTitle();
    saveDescription();
    select(null);
  };
  const setPriority = (priority: TaskPriority) => void run("priority", () => taskActions.update(task.id, { priority }));

  const byId = new Map(tasks.map((x) => [x.id, x]));
  const prereqs = task.dependencies.map((id) => ({ id, task: byId.get(id) }));
  const dependents = tasks.filter((x) => x.dependencies.includes(task.id));
  const candidates = tasks.filter((x) => x.id !== task.id && !task.dependencies.includes(x.id));
  const actions = TRANSITIONS[task.status];
  const met = task.acceptanceCriteria.filter((c) => c.met).length;

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      // Escape in the title reverts it (see the title input); elsewhere
      // (e.g. the description) the edit is saved before the drawer closes.
      close(!(e.target instanceof HTMLInputElement && e.target.classList.contains("tasks-drawer__title")));
    }
  };

  return (
    <aside className="tasks-drawer" aria-label={t("drawer.label", { title: task.title })} onKeyDown={onKeyDown}>
      {dialog}
      {rollbackOpen && (
        <TaskRollbackDialog
          projectId={task.projectId}
          taskId={task.id}
          taskTitle={task.title}
          onClose={() => setRollbackOpen(false)}
          onDone={(message) => {
            setRollbackOpen(false);
            toast("success", message);
          }}
        />
      )}
      <header className="tasks-drawer__header" style={{ ["--status-color" as string]: statusColor(task.status) }}>
        <div className="tasks-drawer__eyebrow">
          <StatusBadge status={task.status} />
          <span className="tasks-mono">#{shortId(task.id)}</span>
          <span className="tasks-drawer__spacer" />
          <IconButton ref={closeRef} label={t("drawer.close")} icon={<X size={15} />} onClick={() => close()} />
        </div>
        <input
          className="tasks-drawer__title"
          value={title}
          aria-label={t("drawer.titleLabel")}
          maxLength={200}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={saveTitle}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setTitle(task.title);
          }}
        />
      </header>

      <div className="tasks-drawer__body">
        <section className="tasks-section" aria-label={t("drawer.statusActions")}>
          <h4 className="tasks-section__title">{t("drawer.status")}</h4>
          {actions.length === 0 ? (
            <p className="tasks-muted">{t("drawer.final", { status: statusLabel(task.status) })}</p>
          ) : (
            <div className="tasks-actions">
              {actions.map((to) => (
                <Button
                  key={to}
                  size="sm"
                  variant={to === "Completed" || to === "Running" || to === "Ready" ? "primary" : DANGER.has(to) ? "danger" : "secondary"}
                  loading={busy === `t:${to}`}
                  disabled={busy !== null}
                  onClick={() => void transition(to)}
                >
                  {t(`actions.${to}`)}
                </Button>
              ))}
            </div>
          )}
          <div className="tasks-actions">
            {(task.status === "Failed" || task.status === "Interrupted") && (
              <Button
                size="sm"
                leftIcon={<RotateCcw size={13} />}
                loading={busy === "retry"}
                disabled={busy !== null}
                onClick={() => void run("retry", () => taskActions.retry(task.id), t("drawer.requeued"))}
              >
                {t("common:actions.retry")}
              </Button>
            )}
            {canRollbackTask(task.status) && (
              <Button size="sm" variant="ghost" leftIcon={<Undo2 size={13} />} disabled={busy !== null} onClick={() => setRollbackOpen(true)}>
                {t("git:taskRollback.action")}
              </Button>
            )}
            {(task.status === "Planned" || task.status === "Cancelled") &&
              (confirmDelete ? (
                <>
                  <Button
                    size="sm"
                    variant="danger"
                    loading={busy === "delete"}
                    onClick={() =>
                      void run("delete", async () => {
                        await taskActions.remove(task.id);
                        select(null);
                      }, t("drawer.deleted"))
                    }
                  >
                    {t("drawer.confirmDelete")}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(false)}>
                    {t("drawer.keep")}
                  </Button>
                </>
              ) : (
                <Button size="sm" variant="ghost" leftIcon={<Trash2 size={13} />} onClick={() => setConfirmDelete(true)}>
                  {t("common:actions.delete")}
                </Button>
              ))}
          </div>
        </section>

        <section className="tasks-section">
          <h4 className="tasks-section__title">{t("drawer.priority")}</h4>
          <div className="tasks-priority-picker" role="radiogroup" aria-label={t("drawer.priority")}>
            {PRIORITIES.map((p) => (
              <button
                key={p}
                type="button"
                role="radio"
                aria-checked={task.priority === p}
                className={clsx("tasks-priority-option", task.priority === p && "tasks-priority-option--active")}
                disabled={busy !== null}
                onClick={() => task.priority !== p && setPriority(p)}
              >
                <PriorityChip priority={p} />
              </button>
            ))}
          </div>
        </section>

        <section className="tasks-section">
          <h4 className="tasks-section__title">{t("drawer.description")}</h4>
          <textarea
            className="tasks-textarea"
            value={description}
            placeholder={t("drawer.descriptionPlaceholder")}
            rows={4}
            aria-label={t("drawer.description")}
            onChange={(e) => setDescription(e.target.value)}
            onBlur={saveDescription}
          />
        </section>

        <section className="tasks-section">
          <h4 className="tasks-section__title">
            {t("drawer.criteria")}
            {task.acceptanceCriteria.length > 0 && (
              <span className="tasks-section__count">
                {met}/{task.acceptanceCriteria.length}
              </span>
            )}
          </h4>
          <ul className="tasks-checklist">
            {task.acceptanceCriteria.map((c, i) => (
              <li key={`${i}-${c.text}`} className={clsx("tasks-check", c.met && "tasks-check--met")}>
                <label>
                  <input
                    type="checkbox"
                    checked={c.met}
                    disabled={busy !== null}
                    onChange={() =>
                      setCriteria(task.acceptanceCriteria.map((x, j) => (j === i ? { ...x, met: !x.met } : x)))
                    }
                  />
                  <span className="tasks-check__box" aria-hidden="true">
                    {c.met && <Check size={11} />}
                  </span>
                  <span>{c.text}</span>
                </label>
                <IconButton
                  size="sm"
                  label={t("drawer.removeCriterion", { text: c.text })}
                  icon={<X size={12} />}
                  disabled={busy !== null}
                  onClick={() => setCriteria(task.acceptanceCriteria.filter((_, j) => j !== i))}
                />
              </li>
            ))}
          </ul>
          <form
            className="tasks-inline-form"
            onSubmit={(e) => {
              e.preventDefault();
              const text = newCriterion.trim();
              if (!text || busy !== null) return;
              setNewCriterion("");
              setCriteria([...task.acceptanceCriteria, { text, met: false }]);
            }}
          >
            <input
              className="tasks-input"
              value={newCriterion}
              placeholder={t("drawer.criterionPlaceholder")}
              aria-label={t("drawer.newCriterion")}
              maxLength={500}
              onChange={(e) => setNewCriterion(e.target.value)}
            />
            <IconButton type="submit" size="sm" label={t("drawer.addCriterion")} icon={<Plus size={13} />} disabled={!newCriterion.trim() || busy !== null} />
          </form>
        </section>

        <PipelineSection taskId={task.id} taskStatus={task.status} onToast={toast} />
        <QualitySection task={task} />
        <ReviewsSection taskId={task.id} onToast={toast} />

        <section className="tasks-section">
          <h4 className="tasks-section__title">
            <GitFork size={13} /> {t("drawer.dependsOn")}
          </h4>
          {prereqs.length === 0 ? (
            <p className="tasks-muted">{t("drawer.noDependencies")}</p>
          ) : (
            <ul className="tasks-links">
              {prereqs.map(({ id, task: dep }) => (
                <li key={id}>
                  <button type="button" className="tasks-link" onClick={() => select(id)}>
                    {dep ? <StatusBadge status={dep.status} /> : null}
                    <span>{dep?.title ?? `#${shortId(id)}`}</span>
                  </button>
                  <IconButton
                    size="sm"
                    label={t("drawer.removeDependency")}
                    icon={<X size={12} />}
                    disabled={busy !== null}
                    onClick={() => void run(`rm:${id}`, () => taskActions.removeDependency(task.id, id))}
                  />
                </li>
              ))}
            </ul>
          )}
          {candidates.length > 0 && (
            <form
              className="tasks-inline-form"
              onSubmit={(e) => {
                e.preventDefault();
                if (!depPick) return;
                const pick = depPick;
                setDepPick("");
                void run("dep", () => taskActions.addDependency(task.id, pick), t("dependencyAdded"));
              }}
            >
              <select
                className="tasks-select"
                value={depPick}
                aria-label={t("drawer.addDependency")}
                onChange={(e) => setDepPick(e.target.value)}
              >
                <option value="">{t("drawer.addDependencyOption")}</option>
                {candidates.map((c) => (
                  <option key={c.id} value={c.id}>
                    {t("drawer.dependencyOption", { title: c.title, status: statusLabel(c.status) })}
                  </option>
                ))}
              </select>
              <IconButton type="submit" size="sm" label={t("drawer.addDependency")} icon={<Plus size={13} />} disabled={!depPick || busy !== null} />
            </form>
          )}
          {dependents.length > 0 && (
            <>
              <h5 className="tasks-subtitle">{t("drawer.blocks")}</h5>
              <ul className="tasks-links">
                {dependents.map((d) => (
                  <li key={d.id}>
                    <button type="button" className="tasks-link" onClick={() => select(d.id)}>
                      <StatusBadge status={d.status} />
                      <span>{d.title}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
        </section>

        <section className="tasks-section">
          <h4 className="tasks-section__title">
            <Coins size={13} /> {t("drawer.costAttempts")}
          </h4>
          <dl className="tasks-stats">
            <div>
              <dt>{t("drawer.cost")}</dt>
              <dd>{fmt.currency(task.usage.costUsd)}</dd>
            </div>
            <div>
              <dt>{t("drawer.tokens")}</dt>
              <dd>{fmt.integer(task.usage.inputTokens + task.usage.outputTokens)}</dd>
            </div>
            <div>
              <dt>{t("drawer.attempts")}</dt>
              <dd>{fmt.integer(task.attempts)}</dd>
            </div>
            <div>
              <dt>{t("drawer.estimate")}</dt>
              <dd>{task.estimateMinutes !== null ? fmt.duration(task.estimateMinutes * 60_000) : "—"}</dd>
            </div>
          </dl>
          {history.executions.length > 0 && (
            <ul className="tasks-executions">
              {history.executions.map((x) => (
                <li key={x.id}>
                  <span className="tasks-mono">#{x.attempt}</span>
                  <span className={clsx("tasks-exec", `tasks-exec--${x.status.toLowerCase()}`)}>{t(`executionStatus.${x.status}`)}</span>
                  <span className="tasks-muted">{fmt.relative(x.startedAt)}</span>
                  {x.summary && <span className="tasks-exec__summary">{x.summary}</span>}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="tasks-section">
          <h4 className="tasks-section__title">
            <FileCode2 size={13} /> {t("drawer.filesTouched")}
          </h4>
          {task.filesTouched.length === 0 ? (
            <p className="tasks-muted">{t("drawer.noFiles")}</p>
          ) : (
            <ul className="tasks-files">
              {task.filesTouched.map((f) => (
                <li key={f} className="tasks-mono">
                  {f}
                </li>
              ))}
            </ul>
          )}
        </section>

        <ContextPreview taskId={task.id} version={task.version} />

        <section className="tasks-section">
          <h4 className="tasks-section__title">
            <History size={13} /> {t("drawer.history")}
          </h4>
          {history.error ? (
            <p className="tasks-error">{history.error}</p>
          ) : history.entries === null ? (
            <div className="tasks-muted">
              <Spinner size={14} /> {t("drawer.loadingHistory")}
            </div>
          ) : (
            <ol className="tasks-timeline">
              {[...history.entries].reverse().map((h) => (
                <li key={h.seq} className="tasks-timeline__item" style={{ ["--status-color" as string]: statusColor(h.to) }}>
                  <div className="tasks-timeline__line">
                    {h.from ? (
                      <>
                        <span>{statusLabel(h.from)}</span> → <strong>{statusLabel(h.to)}</strong>
                      </>
                    ) : (
                      <strong>{t("drawer.created")}</strong>
                    )}
                    {h.forced && <span className="tasks-forced">{t("drawer.forced")}</span>}
                  </div>
                  <div className="tasks-timeline__meta">
                    {actorLabel(h)} · <time dateTime={h.at} title={fmt.date(h.at)}>
                      {fmt.relative(h.at)}
                    </time>
                    {h.reason && h.reason !== "created" && taskReason(h.reason) && <> · {taskReason(h.reason)}</>}
                  </div>
                </li>
              ))}
            </ol>
          )}
        </section>
      </div>
    </aside>
  );
}
