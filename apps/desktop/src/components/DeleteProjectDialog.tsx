/**
 * Confirmation for `projects.delete` (rail context menu, `project.delete`
 * command). The core removes the project's metadata only; files on disk are
 * never touched. The `ProjectDeleted` event updates the stores.
 *
 * While the project still has running work (agents, Manager runs, merges,
 * quality runs, Claude Code / Codex sessions, terminals) the core refuses
 * with `conflict` / `project_busy` and the counts; the dialog lists them and
 * offers to stop that work first (`stopWork: true`).
 */
import { OrkestrError } from "@orkestr/client";
import { FolderX, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";

import { getClient } from "../core/client";
import { ActionDialog } from "../features/files/Dialog";
import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { useAppStore } from "../store/app";
import { unsavedTabCount, useEditorStore } from "../store/editor";

/** Counted kinds of running work in a `project_busy` refusal (`data.<kind>`). */
const WORK_KINDS = ["agents", "managerRuns", "merges", "qualityRuns", "claudeSessions", "codexSessions", "terminals"] as const;
type WorkKind = (typeof WORK_KINDS)[number];
/** Running work by kind (non-zero counts) and whether the Manager is replying. */
interface BusyWork {
  counts: [WorkKind, number][];
  managerChat: boolean;
}

/** The running work of a `conflict` / `project_busy` refusal; `null` for other errors. */
function projectBusyWork(e: unknown): BusyWork | null {
  if (!(e instanceof OrkestrError) || e.code !== "conflict") return null;
  const data = e.data as Record<string, unknown> | null;
  if (typeof data !== "object" || data === null || data.reason !== "project_busy") return null;
  const counts: [WorkKind, number][] = [];
  for (const k of WORK_KINDS) {
    const n = data[k];
    if (typeof n === "number" && n > 0) counts.push([k, n]);
  }
  return { counts, managerChat: data.managerChat === true };
}

export function DeleteProjectDialog() {
  const { t } = useT("shell");
  const projectId = useAppStore((s) => s.deleteProjectId);
  const project = useAppStore((s) => s.projects.find((p) => p.id === s.deleteProjectId) ?? null);
  const close = useAppStore((s) => s.setDeleteProjectId);
  const unsaved = useEditorStore((s) => (projectId ? unsavedTabCount(s, projectId) : 0));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [runningWork, setRunningWork] = useState<BusyWork | null>(null);
  const hasRunningWork = runningWork !== null;

  useEffect(() => {
    setBusy(false);
    setError(null);
    setRunningWork(null);
  }, [projectId]);

  if (!projectId || !project) return null;

  const cancel = () => {
    if (!busy) close(null);
  };

  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      const params = hasRunningWork ? { projectId, stopWork: true } : { projectId };
      await getClient().call("projects.delete", params);
      // The ProjectDeleted event removes it from the stores; drop it locally too
      // in case the event arrives late.
      useAppStore.getState().removeProject(projectId);
      useEditorStore.getState().forgetProject(projectId);
      close(null);
    } catch (e) {
      const work = projectBusyWork(e);
      if (work && !hasRunningWork) {
        setRunningWork(work);
      } else {
        setError(`${t("deleteProject.failed")} ${describeError(e)}`);
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <ActionDialog
      title={t("deleteProject.title", { name: project.name })}
      subtitle={t("deleteProject.subtitle")}
      icon={<FolderX size={18} />}
      tone="danger"
      error={error}
      onCancel={cancel}
      actions={[
        { id: "cancel", label: t("deleteProject.cancel"), variant: "ghost", autoFocus: true, disabled: busy, onSelect: cancel },
        {
          id: "delete",
          label: hasRunningWork ? t("deleteProject.stopAndDelete") : t("deleteProject.confirm"),
          variant: "danger",
          icon: <Trash2 size={14} />,
          busy,
          onSelect: () => void confirm(),
        },
      ]}
    >
      <p>{project.rootPath ? t("deleteProject.filesKept", { path: project.rootPath }) : t("deleteProject.noFolder")}</p>
      {unsaved > 0 && <p role="alert">{t("deleteProject.unsaved", { count: unsaved })}</p>}
      {runningWork && (
        <div role="alert">
          <p>{t("deleteProject.busy")}</p>
          {(runningWork.counts.length > 0 || runningWork.managerChat) && (
            <ul>
              {runningWork.counts.map(([kind, count]) => (
                <li key={kind}>{t(`deleteProject.work.${kind}`, { count })}</li>
              ))}
              {runningWork.managerChat && <li>{t("deleteProject.work.managerChat")}</li>}
            </ul>
          )}
        </div>
      )}
    </ActionDialog>
  );
}
