/**
 * Root of a detached panel window (§28, ADR-0013): frameless, custom title
 * bar with a re-dock button, rendering the same registry panel component.
 * It connects to the same core over RPC (its own WebSocket, same token) —
 * no data flows through the shell. Emergency Stop and approvals stay
 * reachable in every window (§70, ADR-0015).
 */
import "./layout.css";

import { Copy, Minus, PanelLeftOpen, Square, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { ConnectionScreen } from "../../components/ConnectionScreen";
import { CornerStack } from "../../components/CornerStack";
import { PanelBoundary } from "../../components/CrashFallback";
import { TOPIC_GLOBAL } from "@orkestr/protocol";

import { bootstrapCore, getClient } from "../../core/client";
import { applyLanguagePreference, languagePreference, useT } from "../../i18n";
import { isTauri, windowControls } from "../../lib/tauri";
import { PanelBody, UnknownPanelBody } from "../../modules/ModuleGate";
import { useModulesVersion } from "../../modules/store";
import { isExternalDockId } from "../moduleHost/registry";
import { getPanel } from "../../panels/registry";
import { followActiveProject, useAppStore } from "../../store/app";
import { useAiUiRuntime } from "../aiui/useAiUiRuntime";
import { hostPanelIntents } from "../files/actions";
import { Toasts } from "../notifications/NotificationCenter";
import { usePerformanceRuntime } from "../performance/usePerformanceRuntime";
import { EmergencyStopButton } from "../security/EmergencyStop";
import { ApprovalsBadge } from "../security/ApprovalsInbox";
import { SecurityLayer } from "../security/SecurityLayer";
import { useSettingsStore } from "../settings/settingsStore";
import { useThemeEngine } from "../theme/ThemeRuntime";
import type { DetachedRoute } from "./route";
import { windowsApi } from "./windowsApi";

/** Follows settings (language, theme) like the main window, without its side effects (onboarding, tray, resume). */
function useDetachedSettings(ready: boolean) {
  useEffect(() => {
    if (!ready) return;
    const apply = () => {
      const s = useSettingsStore.getState().settings;
      if (!s) return;
      if (s.language !== languagePreference()) void applyLanguagePreference(s.language);
      const app = useAppStore.getState();
      if (s.themeId && s.themeId !== app.themeId) app.setThemeId(s.themeId);
    };
    const off = useSettingsStore.subscribe((s, prev) => {
      if (s.settings !== prev.settings) apply();
    });
    const unsubscribe = getClient().subscribe([TOPIC_GLOBAL], (ev) => {
      if (ev.kind === "SettingsChanged") useSettingsStore.getState().applyRemote(ev.payload.settings);
    });
    void useSettingsStore.getState().load();
    return () => {
      off();
      unsubscribe();
    };
  }, [ready]);
}

function DetachedTitleBar({ route }: { route: DetachedRoute }) {
  const { t } = useT(["layout", "shell"]);
  const def = getPanel(route.panelId);
  const project = useAppStore((s) => s.projects.find((p) => p.id === s.activeProjectId) ?? null);
  const [maximized, setMaximized] = useState(false);
  const native = isTauri();
  const Icon = def?.icon;

  useEffect(() => {
    if (!native) return;
    let unlisten: (() => void) | undefined;
    const sync = () => void windowControls.isMaximized().then(setMaximized, () => {});
    sync();
    windowControls.onResized(sync).then((u) => (unlisten = u), () => {});
    return () => unlisten?.();
  }, [native]);

  return (
    <header className="titlebar titlebar--detached" data-tauri-drag-region>
      <div className="titlebar__brand" data-tauri-drag-region>
        {Icon && <Icon size={15} className="detached__icon" />}
        <span className="detached__title" data-tauri-drag-region>
          {def?.title ?? route.panelId}
        </span>
        {project && (
          <>
            <span className="titlebar__sep" data-tauri-drag-region>
              /
            </span>
            <span className="titlebar__project" title={project.name} data-tauri-drag-region>
              <span className="titlebar__project-dot" style={{ background: project.color ?? undefined }} />
              <span className="titlebar__project-name" data-tauri-drag-region>
                {project.name}
              </span>
            </span>
          </>
        )}
      </div>
      <div className="titlebar__spacer" data-tauri-drag-region />
      <div className="sec-titlebar-group">
        <ApprovalsBadge />
        <EmergencyStopButton />
      </div>
      <div className="titlebar__controls">
        <button type="button" className="titlebar__ctl detached__redock" title={t("detached.redock")} aria-label={t("detached.redock")} onClick={() => void windowsApi.redockSelf()}>
          <PanelLeftOpen size={15} />
        </button>
        {native && (
          <>
            <button type="button" className="titlebar__ctl" aria-label={t("shell:titleBar.minimize")} onClick={() => void windowControls.minimize()}>
              <Minus size={15} />
            </button>
            <button
              type="button"
              className="titlebar__ctl"
              aria-label={maximized ? t("shell:titleBar.restore") : t("shell:titleBar.maximize")}
              onClick={() => void windowControls.toggleMaximize()}
            >
              {maximized ? <Copy size={13} style={{ transform: "scaleX(-1)" }} /> : <Square size={12} />}
            </button>
            <button type="button" className="titlebar__ctl titlebar__ctl--close" aria-label={t("detached.close")} title={t("detached.close")} onClick={() => void windowControls.close()}>
              <X size={16} />
            </button>
          </>
        )}
      </div>
    </header>
  );
}

function DetachedBody({ route }: { route: DetachedRoute }) {
  // The window follows the project picked in the main window
  // (followActiveProject); the route's project only seeds it (see below).
  const activeProjectId = useAppStore((s) => s.activeProjectId);
  // External module panels resolve once the module list arrives.
  useModulesVersion();
  const def = getPanel(route.panelId);
  if (!def) return <UnknownPanelBody panelId={route.panelId} external={isExternalDockId(route.panelId)} />;
  return (
    <div className="detached__panel panel-host">
      <PanelBoundary panelId={route.panelId} title={def.title} resetKey={activeProjectId}>
        <PanelBody def={def} projectId={activeProjectId} />
      </PanelBoundary>
    </div>
  );
}

/**
 * The project a detached window starts on: the main window's active project
 * (shared storage), else the one it was detached with. Afterwards it follows
 * the main window (followActiveProject), never the stale route.
 */
function seedDetachedProject(route: DetachedRoute): void {
  const s = useAppStore.getState();
  if (s.activeProjectId === null && !s.projectClosed && route.projectId) useAppStore.setState({ activeProjectId: route.projectId });
}

export function DetachedPanelApp({ route }: { route: DetachedRoute }) {
  const [ready, setReady] = useState(false);
  const connected = useAppStore((s) => s.connection.state === "open");
  useThemeEngine(ready);
  useDetachedSettings(ready);
  // Like the main window and the HUD: the user's Performance Mode (with auto
  // Battery Saver and the frame budget), policy on <html>, pause while
  // hidden/minimized — and the AI-editable UI prefs (density, font scale).
  usePerformanceRuntime(connected, { pauseWhenInactive: true });
  useAiUiRuntime(connected, false);
  // This window hosts exactly its panel: files to open / Manager requests
  // aimed at it from other windows land here.
  useEffect(() => hostPanelIntents((panelId) => panelId === route.panelId), [route.panelId]);
  const boot = useCallback(() => {
    bootstrapCore().then(
      () => setReady(true),
      (e: unknown) => console.error("core bootstrap failed", e),
    );
  }, []);
  useEffect(() => boot(), [boot]);
  // Follow the project picked in the main window (only the main window persists it).
  useState(() => seedDetachedProject(route));
  useEffect(() => followActiveProject(), []);
  useEffect(() => {
    const def = getPanel(route.panelId);
    if (def) document.title = `${def.title} — Orkestr`;
  }, [route.panelId]);

  return (
    <div className="app app--detached">
      <div className="app__backdrop" aria-hidden="true" />
      <DetachedTitleBar route={route} />
      {ready ? (
        <main className="detached__main">
          <DetachedBody route={route} />
        </main>
      ) : (
        <ConnectionScreen onRetry={boot} />
      )}
      <SecurityLayer connected={ready} />
      <CornerStack>
        <Toasts />
      </CornerStack>
    </div>
  );
}
