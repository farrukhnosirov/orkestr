import type { DeviceRecord } from "@orkestr/client";
import { Button, Tabs } from "@orkestr/ui";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { LinkState } from "../App";
import { areaEnabled, areasEnabled, useModules } from "../modules";
import { EditorPanel } from "../panels/EditorPanel";
import { ApprovalsPanel, ProjectsPanel, TasksPanel } from "../panels/lists";
import { SettingsPanel } from "../panels/SettingsPanel";
import { TerminalPanel } from "../panels/TerminalPanel";
import type { RemoteClient } from "../remote";

const TABS = ["projects", "tasks", "approvals", "terminal", "editor", "settings"] as const;
type Tab = (typeof TABS)[number];

const isTab = (s: unknown): s is Tab => typeof s === "string" && (TABS as readonly string[]).includes(s);

/**
 * RPC areas each tab needs (Orkestr 2.0 modules): a tab is hidden while a
 * disabled module owns one of them. The current tabs only use core areas;
 * the device tab's Web Push part follows `push` (remote access) on its own.
 */
const TAB_AREAS: Readonly<Record<Tab, readonly string[]>> = {
  projects: ["projects"],
  tasks: ["tasks"],
  approvals: ["approvals"],
  terminal: ["terminal"],
  editor: ["files"],
  settings: [],
};

/** Tab named by the URL hash (`/#approvals`, set by a notification click). */
function tabFromLocation(): Tab | null {
  if (typeof location === "undefined") return null;
  const h = location.hash.replace(/^#/, "");
  return isTab(h) ? h : null;
}

/** Compact remote workspace over the E2E channel. */
export function Workspace({
  client,
  device,
  link = "open",
  onLogout,
  onForget,
}: {
  client: RemoteClient;
  device: DeviceRecord;
  link?: LinkState;
  onLogout: () => void;
  onForget: () => void;
}) {
  const { t } = useTranslation();
  const [tab, setTabState] = useState<Tab>(() => tabFromLocation() ?? "projects");
  // Panels mount on first visit and then stay mounted (hidden), so switching
  // tabs keeps the terminal session and unsaved editor text.
  const [visited, setVisited] = useState<ReadonlySet<Tab>>(() => new Set([tab]));
  const [projectId, setProjectId] = useState<string | null>(null);
  const modules = useModules(client);
  const tabs = TABS.filter((id) => areasEnabled(TAB_AREAS[id], modules));
  // A tab whose module was switched off falls back to the first available one.
  const shown: Tab = tabs.includes(tab) ? tab : (tabs[0] ?? "settings");

  const setTab = (next: Tab) => {
    setTabState(next);
    setVisited((v) => (v.has(next) ? v : new Set([...v, next])));
  };

  // A notification click focuses this window and asks for a tab (see public/sw.js).
  useEffect(() => {
    const sw = typeof navigator !== "undefined" ? navigator.serviceWorker : undefined;
    const onMessage = (e: MessageEvent) => {
      const data = e.data as { type?: unknown; tab?: unknown } | null;
      if (data?.type === "orkestr:navigate" && isTab(data.tab)) setTab(data.tab);
    };
    const onHash = () => {
      const h = tabFromLocation();
      if (h) setTab(h);
    };
    sw?.addEventListener("message", onMessage);
    sw?.startMessages?.();
    window.addEventListener("hashchange", onHash);
    return () => {
      sw?.removeEventListener("message", onMessage);
      window.removeEventListener("hashchange", onHash);
    };
  }, []);

  const panel = (id: Tab, node: ReactNode) =>
    (visited.has(id) || id === shown) && tabs.includes(id) ? (
      <div key={id} role="tabpanel" aria-label={t(`tabs.${id}`)} hidden={shown !== id}>
        {node}
      </div>
    ) : null;

  return (
    <div className="web-app">
      <header className="web-header">
        <strong>{t("app.title")}</strong>
        <span className="web-muted">{device.coreId}</span>
        <Button size="sm" variant="ghost" onClick={onLogout}>
          {t("app.logout")}
        </Button>
      </header>
      {link === "reconnecting" && (
        <p role="status" className="web-banner">
          {t("app.reconnecting")}
        </p>
      )}
      <Tabs
        aria-label={t("app.sections")}
        className="web-tabs"
        items={tabs.map((id) => ({ id, label: t(`tabs.${id}`) }))}
        value={shown}
        onChange={setTab}
      />
      <div className="web-body">
        {panel(
          "projects",
          <ProjectsPanel
            client={client}
            selected={projectId}
            onSelect={(id) => {
              setProjectId(id);
              setTab("tasks");
            }}
          />,
        )}
        {panel("tasks", <TasksPanel client={client} projectId={projectId} />)}
        {panel("approvals", <ApprovalsPanel client={client} />)}
        {panel("terminal", <TerminalPanel client={client} projectId={projectId} />)}
        {panel("editor", <EditorPanel client={client} projectId={projectId} />)}
        {panel("settings", <SettingsPanel client={client} device={device} onForget={onForget} pushEnabled={areaEnabled("push", modules)} />)}
      </div>
    </div>
  );
}
