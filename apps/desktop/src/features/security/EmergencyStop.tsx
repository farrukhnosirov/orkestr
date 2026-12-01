import { Button, Kbd } from "@orkestr/ui";
import { clsx } from "clsx";
import { FolderX, OctagonX, RotateCcw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { useT } from "../../i18n";
import { useAppStore } from "../../store/app";
import { activeFlags } from "./logic";
import { errorMessage, resetEmergency, stopAllAi, stopProjectAi, useSecurityStore } from "./store";
import { Overlay } from "../../components/Overlay";

/**
 * Shortcut of the registered `ai.stopAll` command (coreCommands). Not
 * Ctrl+Shift+Esc: Windows takes that chord for Task Manager before the
 * webview sees it.
 */
export const STOP_SHORTCUT = "Ctrl+Shift+Backspace";

/** Always-visible red Emergency Stop button (title bar). */
export function EmergencyStopButton() {
  const setConfirm = useSecurityStore((s) => s.setConfirmStopOpen);
  const stopped = useSecurityStore((s) => s.flags.allStopped);
  const { t } = useT("security");
  return (
    <button
      type="button"
      className={clsx("sec-estop", stopped && "sec-estop--engaged")}
      aria-label={stopped ? t("emergency.buttonEngagedAria") : t("emergency.buttonAria")}
      title={stopped ? t("emergency.buttonEngagedTitle") : t("emergency.buttonTitle", { shortcut: STOP_SHORTCUT })}
      onClick={() => setConfirm(true)}
    >
      <OctagonX size={15} />
      <span>{stopped ? t("emergency.buttonEngaged") : t("emergency.button")}</span>
    </button>
  );
}

/**
 * Confirmation dialog for Stop All AI (and re-arming afterwards), and for
 * Stop Project (§52) — scoped to the project it was opened for, or offered
 * for the active project next to Stop All.
 */
export function EmergencyConfirmDialog() {
  const open = useSecurityStore((s) => s.confirmStopOpen);
  const setOpen = useSecurityStore((s) => s.setConfirmStopOpen);
  const flags = useSecurityStore((s) => s.flags);
  const pushToast = useSecurityStore((s) => s.pushToast);
  const scopedId = useSecurityStore((s) => s.stopProjectId);
  const activeProjectId = useAppStore((s) => s.activeProjectId);
  const projects = useAppStore((s) => s.projects);
  const { t } = useT(["security", "common"]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirmRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (open) {
      setError(null);
      setBusy(false);
      // Stopping is the safe default action (Enter). Lifting the stop is not:
      // the shortcut pressed twice plus Enter must never re-arm the agents, so
      // while stopped the focus rests on "Close" and lifting takes a click.
      requestAnimationFrame(() => (useSecurityStore.getState().flags.allStopped ? closeRef : confirmRef).current?.focus());
    }
  }, [open]);

  if (!open) return null;
  const close = () => !busy && setOpen(false);
  const active = activeFlags(flags);
  // Stop Project: the project the dialog was opened for, else the active one.
  const projectId = scopedId ?? activeProjectId;
  const project = projectId ? (projects.find((p) => p.id === projectId) ?? null) : null;
  const projectOnly = scopedId !== null && project !== null && !flags.allStopped;

  const stopProject = async () => {
    if (!project) return;
    setBusy(true);
    setError(null);
    try {
      const r = await stopProjectAi(project.id);
      pushToast({
        title: t("toast.projectStoppedTitle", { name: project.name }),
        body: t("toast.stoppedBody", {
          agents: t("toast.agentsStopped", { count: r.agentsStopped }),
          approvals: t("toast.approvalsCancelled", { count: r.approvalsCancelled }),
        }),
        tone: "danger",
      });
      setOpen(false);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const stop = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await stopAllAi();
      pushToast({
        title: t("toast.stoppedTitle"),
        body: t("toast.stoppedBody", {
          agents: t("toast.agentsStopped", { count: r.agentsStopped }),
          approvals: t("toast.approvalsCancelled", { count: r.approvalsCancelled }),
        }),
        tone: "danger",
      });
      setOpen(false);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const rearm = async () => {
    setBusy(true);
    setError(null);
    try {
      await resetEmergency();
      pushToast({ title: t("toast.rearmedTitle"), body: t("toast.rearmedBody"), tone: "success" });
      setOpen(false);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Overlay onDismiss={close}>
      <div
        className="dialog sec-estop-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="sec-estop-title"
        aria-describedby="sec-estop-desc"
        onKeyDown={(e) => e.key === "Escape" && close()}
      >
        <header className="dialog__header">
          <div className="dialog__icon sec-estop-dialog__icon">
            <OctagonX size={18} />
          </div>
          <div>
            <h2 id="sec-estop-title" className="dialog__title">
              {flags.allStopped ? t("emergency.titleEngaged") : projectOnly ? t("emergency.titleProject", { name: project.name }) : t("emergency.title")}
            </h2>
            <p id="sec-estop-desc" className="dialog__subtitle">
              {flags.allStopped ? t("emergency.descriptionEngaged") : projectOnly ? t("emergency.descriptionProject") : t("emergency.description")}
            </p>
          </div>
          <button type="button" className="dialog__close" aria-label={t("common:actions.close")} onClick={close}>
            <X size={16} />
          </button>
        </header>
        <div className="dialog__body">
          {active.length > 0 && (
            <ul className="sec-flag-list" aria-label={t("emergency.activeControls")}>
              {active.map((f) => (
                <li key={f}>{f}</li>
              ))}
            </ul>
          )}
          {error && (
            <p className="sec-error" role="alert">
              {error}
            </p>
          )}
        </div>
        <footer className="dialog__footer">
          <Button ref={closeRef} variant="ghost" onClick={close} disabled={busy}>
            {flags.allStopped ? t("common:actions.close") : t("common:actions.cancel")}
          </Button>
          {flags.allStopped ? (
            <Button variant="secondary" leftIcon={<RotateCcw size={14} />} loading={busy} onClick={() => void rearm()}>
              {t("emergency.rearm")}
            </Button>
          ) : projectOnly ? (
            <>
              <Button variant="secondary" leftIcon={<OctagonX size={14} />} disabled={busy} onClick={() => void stop()}>
                {t("emergency.stopAll")}
              </Button>
              <Button ref={confirmRef} variant="danger" leftIcon={<FolderX size={14} />} loading={busy} onClick={() => void stopProject()}>
                {t("emergency.stopProject")} <Kbd>Enter</Kbd>
              </Button>
            </>
          ) : (
            <>
              {project && (
                <Button
                  variant="secondary"
                  leftIcon={<FolderX size={14} />}
                  disabled={busy}
                  title={t("emergency.stopProjectTitle", { name: project.name })}
                  onClick={() => void stopProject()}
                >
                  {t("emergency.stopProjectNamed", { name: project.name })}
                </Button>
              )}
              <Button ref={confirmRef} variant="danger" leftIcon={<OctagonX size={14} />} loading={busy} onClick={() => void stop()}>
                {t("emergency.stopAll")} <Kbd>Enter</Kbd>
              </Button>
            </>
          )}
        </footer>
      </div>
    </Overlay>
  );
}
