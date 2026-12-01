/**
 * What an ErrorBoundary shows instead of a crashed panel or window: a short
 * explanation and a way back (remount the panel / reload the window).
 */
import { Button, EmptyState } from "@orkestr/ui";
import { RotateCcw, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

import { useT } from "../i18n";
import { ErrorBoundary } from "./ErrorBoundary";

function PanelCrash({ title, onReload }: { title: string; onReload: () => void }) {
  const { t } = useT("shell");
  return (
    <div className="panel-crash" role="alert">
      <EmptyState
        icon={<TriangleAlert size={28} />}
        title={t("workspace.panelCrashedTitle", { title })}
        description={t("workspace.panelCrashedBody")}
        action={
          <Button variant="primary" leftIcon={<RotateCcw size={14} />} onClick={onReload}>
            {t("workspace.reloadPanel")}
          </Button>
        }
      />
    </div>
  );
}

function WindowCrash() {
  const { t } = useT("shell");
  return (
    <div className="window-crash" role="alert">
      <EmptyState
        icon={<TriangleAlert size={32} />}
        title={t("workspace.windowCrashedTitle")}
        description={t("workspace.windowCrashedBody")}
        action={
          <Button variant="primary" leftIcon={<RotateCcw size={14} />} onClick={() => window.location.reload()}>
            {t("workspace.reloadWindow")}
          </Button>
        }
      />
    </div>
  );
}

/** One panel (dock tab or detached window body): a crash stays inside it. */
export function PanelBoundary({ panelId, title, resetKey, children }: { panelId: string; title: string; resetKey?: unknown; children: ReactNode }) {
  return (
    <ErrorBoundary name={`panel ${panelId}`} resetKey={resetKey} fallback={(reset) => <PanelCrash title={title} onReload={reset} />}>
      {children}
    </ErrorBoundary>
  );
}

/** The whole window: the last line of defence (no blank window). */
export function RootBoundary({ children }: { children: ReactNode }) {
  return (
    <ErrorBoundary name="window" fallback={<WindowCrash />}>
      {children}
    </ErrorBoundary>
  );
}
