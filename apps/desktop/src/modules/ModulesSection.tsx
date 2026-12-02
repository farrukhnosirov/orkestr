/**
 * Settings → Modules (Orkestr 2.0): built-in and external modules with
 * on/off switches, state, dependencies, a themed confirmation before a
 * cascading disable and a "restart required" banner. External modules also
 * get start / stop of their backend, the backend log (live), the quarantine
 * reason with "Lift quarantine and enable again", "Stopped by the emergency
 * stop" with "Start", "Waiting for <built-in module>" with "Enable …",
 * "Remove" (themed confirmation) and "Install from file…" (`InstallModuleDialog`).
 */
import { OrkestrError } from "@orkestr/client";
import type { ModuleInfo, ModuleState } from "@orkestr/protocol";
import { Badge, Button, type Tone } from "@orkestr/ui";
import { Hourglass, OctagonX, PackagePlus, Play, RotateCcw, ScrollText, ShieldAlert, Square, Trash2 } from "lucide-react";
import { useState } from "react";

import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { SettingGroup, SettingRow, Switch } from "../features/settings/controls";
import { shellControls } from "../lib/tauri";
import { useConfirm } from "../panels/confirm";
import { useAppStore } from "../store/app";
import { restartExternalModule } from "./actions";
import { BUILTIN_MODULE_IDS } from "./catalog";
import { externalStatusOf, hasBackend, quarantineReason, stoppedByEmergency, waitingForModules } from "./external";
import { type CoreRestartPhase, restartExternalCore } from "./coreRestart";
import { MODULE_METHODS, modulesApi } from "./externalApi";
import { InstallModuleDialog } from "./InstallModuleDialog";
import { ModuleLogsDialog } from "./ModuleLogsDialog";
import { moduleDescription, moduleName } from "./names";
import { loadModules, modulesClient, setModuleEnabled, useModulesStore } from "./store";
import "./modules.css";

const STATE_TONE: Record<ModuleState, Tone> = {
  running: "success",
  stopped: "neutral",
  disabled: "neutral",
  failed: "danger",
  restartRequired: "warning",
  starting: "info",
};

/** RPC that uninstalls an external module (while null the "Remove" button stays hidden). */
const EXTERNAL_REMOVE_METHOD: string | null = MODULE_METHODS.uninstall;

/** What an external row can do besides the switch. */
type ExternalAction = "start" | "stop" | "logs" | "remove" | "reenable" | "enableRequired";

/** Built-in modules in catalogue order (unknown built-ins from a newer core last). */
export function orderBuiltins(list: readonly ModuleInfo[]): ModuleInfo[] {
  const rank = (id: string) => {
    const i = (BUILTIN_MODULE_IDS as readonly string[]).indexOf(id);
    return i < 0 ? BUILTIN_MODULE_IDS.length : i;
  };
  return list.filter((m) => m.kind === "builtin").sort((a, b) => rank(a.id) - rank(b.id) || a.id.localeCompare(b.id));
}

/** Enabled modules that would be disabled with `id` (direct and transitive dependents). */
export function enabledDependents(id: string, list: readonly ModuleInfo[]): string[] {
  const byId = new Map(list.map((m) => [m.id, m]));
  const out: string[] = [];
  const queue = [id];
  while (queue.length > 0) {
    const cur = byId.get(queue.shift() ?? "");
    for (const dep of cur?.requiredBy ?? []) {
      if (dep === id || out.includes(dep) || !byId.get(dep)?.enabled) continue;
      out.push(dep);
      queue.push(dep);
    }
  }
  return out;
}

/** Dependent ids from a `conflict` answer of `modules.setEnabled` (data `{ module, requiredBy }`). */
function conflictDependents(e: unknown): string[] | null {
  if (!(e instanceof OrkestrError) || e.code !== "conflict") return null;
  const data = e.data as Record<string, unknown> | null;
  for (const key of ["requiredBy", "dependents"]) {
    const v = data?.[key];
    if (Array.isArray(v) && v.every((x) => typeof x === "string")) return v as string[];
  }
  return [];
}

/** Builds placeholder rows when the core cannot list modules (older core: all on). */
function catalogueRows(): ModuleInfo[] {
  return BUILTIN_MODULE_IDS.map((id) => ({
    id,
    kind: "builtin",
    enabled: true,
    state: "running",
    requires: [],
    requiredBy: [],
    areas: [],
    version: "",
    name: null,
    description: null,
    error: null,
  }));
}

function ModuleRow({
  info,
  all,
  busy,
  readOnly,
  onToggle,
  onAction,
}: {
  info: ModuleInfo;
  all: readonly ModuleInfo[];
  busy: boolean;
  readOnly: boolean;
  onToggle: (info: ModuleInfo, next: boolean) => void;
  onAction?: (info: ModuleInfo, action: ExternalAction) => void;
}) {
  const { t } = useT("modules");
  const name = moduleName(info.id, info);
  const description = moduleDescription(info.id, info);
  const names = (ids: readonly string[]) => ids.map((id) => moduleName(id, all.find((m) => m.id === id))).join(", ");
  const external = info.kind === "external";
  const ext = externalStatusOf(info);
  const quarantine = external ? quarantineReason(info) : null;
  const backend = external && hasBackend(info);
  const running = info.state === "running";
  // Starting: the core is bringing the backend up — neither Start nor Stop until it settles.
  const starting = info.state === "starting";
  const emergency = stoppedByEmergency(info);
  const waiting = waitingForModules(info, all);
  const act = (a: ExternalAction) => onAction?.(info, a);
  return (
    <SettingRow
      title={
        <span className="mod-row__title">
          {name}
          {!readOnly && quarantine === null && <Badge tone={STATE_TONE[info.state]}>{t(`state.${info.state}`)}</Badge>}
          {quarantine !== null && <Badge tone="danger">{t("external.quarantine")}</Badge>}
          {external && <Badge tone="violet">{t("section.external")}</Badge>}
          {external && info.version && <Badge>{t("section.version", { version: info.version })}</Badge>}
          {ext && !ext.module.trusted && <Badge tone="warning">{t("external.untrustedBadge")}</Badge>}
        </span>
      }
      description={
        <span className="mod-row__meta">
          {description && <span>{description}</span>}
          {ext && <span className="mod-row__deps">{t("external.publisher", { publisher: ext.module.manifest.publisher, id: info.id })}</span>}
          {info.requires.length > 0 && <span className="mod-row__deps">{t("section.requires", { list: names(info.requires) })}</span>}
          {info.requiredBy.length > 0 && <span className="mod-row__deps">{t("section.requiredBy", { list: names(info.requiredBy) })}</span>}
          {quarantine !== null && (
            <span className="mod-row__quarantine" role="alert">
              <ShieldAlert size={14} aria-hidden="true" />
              <span>{t("external.quarantineReason", { reason: quarantine || t("external.noReason") })}</span>
              <Button size="sm" variant="primary" disabled={busy || readOnly} onClick={() => act("reenable")}>
                {t("external.reenable")}
              </Button>
            </span>
          )}
          {emergency && (
            <span className="mod-row__notice" role="status">
              <OctagonX size={14} aria-hidden="true" />
              <span>{t("external.emergencyStopped")}</span>
            </span>
          )}
          {waiting.length > 0 && (
            <span className="mod-row__notice" role="status">
              <Hourglass size={14} aria-hidden="true" />
              <span>{t("external.waitingFor", { list: names(waiting) })}</span>
              <Button size="sm" variant="primary" disabled={busy || readOnly} onClick={() => act("enableRequired")}>
                {t("external.enableRequired", { list: names(waiting) })}
              </Button>
            </span>
          )}
          {info.error && quarantine === null && !emergency && waiting.length === 0 && (
            <span className="mod-row__error">{t("section.error", { error: info.error })}</span>
          )}
        </span>
      }
    >
      <span className="mod-row__controls">
        {external && backend && info.enabled && quarantine === null && waiting.length === 0 && (
          <Button
            size="sm"
            variant={emergency ? "primary" : "ghost"}
            leftIcon={running ? <Square size={13} /> : <Play size={13} />}
            loading={starting}
            disabled={busy || readOnly || starting}
            onClick={() => act(running ? "stop" : "start")}
          >
            {starting ? t("state.starting") : running ? t("external.stop") : t("external.start")}
          </Button>
        )}
        {external && backend && (
          <Button size="sm" variant="ghost" leftIcon={<ScrollText size={13} />} disabled={readOnly} onClick={() => act("logs")}>
            {t("external.logs")}
          </Button>
        )}
        {external && EXTERNAL_REMOVE_METHOD !== null && (
          <Button size="sm" variant="ghost" leftIcon={<Trash2 size={13} />} disabled={busy || readOnly} onClick={() => act("remove")}>
            {t("section.remove")}
          </Button>
        )}
        <Switch
          checked={info.enabled}
          label={t("section.toggle", { name })}
          busy={busy}
          disabled={readOnly}
          onChange={(next) => onToggle(info, next)}
        />
      </span>
    </SettingRow>
  );
}

export function ModulesSection() {
  const { t } = useT("modules");
  const status = useModulesStore((s) => s.status);
  const modules = useModulesStore((s) => s.modules);
  // External rows read their install records (quarantine, backend, signer).
  useModulesStore((s) => s.installed);
  const restartFlag = useModulesStore((s) => s.restartRequired);
  const error = useModulesStore((s) => s.error);
  const [busy, setBusy] = useState<string | null>(null);
  const { confirm, dialog } = useConfirm();
  const [installing, setInstalling] = useState(false);
  const [logsFor, setLogsFor] = useState<ModuleInfo | null>(null);

  const readOnly = status !== "ready";
  const rows = status === "ready" ? modules : catalogueRows();
  const builtins = orderBuiltins(rows);
  const externals = rows.filter((m) => m.kind === "external");
  const restart = restartFlag || modules.some((m) => m.state === "restartRequired");
  // An embedded core restarts with the app; a separately running core
  // (`orkestrd`, or any core a browser is connected to) restarts itself
  // over RPC and this window reconnects (Orkestr 2.1).
  const coreMode = useAppStore((s) => s.connection.mode);
  const serviceCore = coreMode === "external" || coreMode === "browser";
  const canRestart = serviceCore || shellControls.canRestart();
  const [restarting, setRestarting] = useState(false);
  const [restartPhase, setRestartPhase] = useState<CoreRestartPhase | null>(null);

  const restartApp = async () => {
    if (restarting) return;
    const ok = await confirm({
      title: t(serviceCore ? "restart.confirmTitleService" : "restart.confirmTitle"),
      message: t(serviceCore ? "restart.confirmBodyService" : "restart.confirmBody"),
      confirmLabel: t("restart.confirm"),
      tone: "warning",
    });
    if (!ok) return;
    setRestarting(true);
    try {
      const client = serviceCore ? modulesClient() : null;
      if (client) {
        await restartExternalCore(client, { onPhase: setRestartPhase });
        // The new process applied every pending change.
        useModulesStore.getState().patch({ restartRequired: false });
        await loadModules();
        useNotificationsStore.getState().notify("Success", t("restart.done"));
        setRestarting(false);
        setRestartPhase(null);
      } else {
        await shellControls.restart();
      }
    } catch (e) {
      setRestarting(false);
      setRestartPhase(null);
      useNotificationsStore.getState().notify("Error", t("restart.failed"), describeError(e));
    }
  };

  const cascadeConfirmed = (info: ModuleInfo, dependents: readonly string[]) =>
    confirm({
      title: t("cascade.title", { name: moduleName(info.id, info) }),
      message: t("cascade.body", { list: dependents.map((id) => moduleName(id, modules.find((m) => m.id === id))).join(", ") }),
      confirmLabel: t("cascade.confirm"),
      tone: "warning",
    });

  const toggle = async (info: ModuleInfo, next: boolean) => {
    if (busy) return;
    let cascade = false;
    if (!next) {
      const dependents = enabledDependents(info.id, modules);
      if (dependents.length > 0) {
        if (!(await cascadeConfirmed(info, dependents))) return;
        cascade = true;
      }
    }
    setBusy(info.id);
    try {
      try {
        await setModuleEnabled(info.id, next, cascade);
      } catch (e) {
        // The core knows of dependents we did not see (stale list): ask, then cascade.
        const dependents = !next && !cascade ? conflictDependents(e) : null;
        if (dependents === null) throw e;
        if (!(await cascadeConfirmed(info, dependents.length > 0 ? dependents : info.requiredBy))) return;
        await setModuleEnabled(info.id, next, true);
      }
    } catch (e) {
      useNotificationsStore.getState().notify("Error", t("toast.changeFailed", { name: moduleName(info.id, info) }), describeError(e));
    } finally {
      setBusy(null);
    }
  };

  const notify = useNotificationsStore.getState().notify;

  const removeExternal = async (info: ModuleInfo) => {
    const name = moduleName(info.id, info);
    const ok = await confirm({
      title: t("remove.title", { name }),
      message: t("remove.body", { name }),
      confirmLabel: t("remove.confirm"),
      tone: "danger",
    });
    if (!ok) return;
    setBusy(info.id);
    try {
      await modulesApi.uninstall(info.id);
      await loadModules();
      notify("Success", t("toast.removed", { name }));
    } catch (e) {
      notify("Error", t("toast.removeFailed", { name }), describeError(e));
    } finally {
      setBusy(null);
    }
  };

  const startStop = async (info: ModuleInfo, start: boolean) => {
    const name = moduleName(info.id, info);
    setBusy(info.id);
    try {
      if (start) await modulesApi.start(info.id);
      else await modulesApi.stop(info.id);
      await loadModules();
    } catch (e) {
      notify("Error", t(start ? "toast.startFailed" : "toast.stopFailed", { name }), describeError(e));
    } finally {
      setBusy(null);
    }
  };

  /** Enables the built-in modules an external one waits for (the core then starts it). */
  const enableRequiredModules = async (info: ModuleInfo) => {
    for (const id of waitingForModules(info, modules)) {
      try {
        await setModuleEnabled(id, true, false);
      } catch (e) {
        notify("Error", t("toast.enableFailed", { name: moduleName(id, modules.find((m) => m.id === id)) }), describeError(e));
        return;
      }
    }
  };

  const onAction = (info: ModuleInfo, action: ExternalAction) => {
    if (busy && action !== "logs") return;
    switch (action) {
      case "logs":
        setLogsFor(info);
        break;
      case "remove":
        void removeExternal(info);
        break;
      case "start":
      case "stop":
        void startStop(info, action === "start");
        break;
      case "reenable":
        setBusy(info.id);
        void restartExternalModule(info.id).finally(() => setBusy(null));
        break;
      case "enableRequired":
        setBusy(info.id);
        void enableRequiredModules(info).finally(() => setBusy(null));
        break;
    }
  };

  const renderRows = (list: readonly ModuleInfo[]) =>
    list.map((m) => (
      <ModuleRow
        key={m.id}
        info={m}
        all={rows}
        busy={busy === m.id}
        readOnly={readOnly}
        onToggle={(i, n) => void toggle(i, n)}
        onAction={onAction}
      />
    ));

  return (
    <div className="mod-section">
      <p className="mod-section__intro">{t("section.intro")}</p>
      {restart && (
        <div className="mod-banner" role="status">
          <RotateCcw size={16} aria-hidden="true" />
          <div className="mod-banner__text">
            <div className="mod-banner__title">{t("restart.title")}</div>
            <div>{serviceCore ? t("restart.bodyService") : canRestart ? t("restart.bodyNative") : t("restart.body")}</div>
            {restartPhase && restartPhase !== "done" && (
              <div className="mod-banner__progress" role="status" aria-live="polite">
                {t(restartPhase === "reconnecting" ? "restart.progressReconnecting" : "restart.progress")}
              </div>
            )}
          </div>
          {canRestart && (
            <Button size="sm" variant="primary" leftIcon={<RotateCcw size={13} />} loading={restarting} onClick={() => void restartApp()}>
              {t("restart.button")}
            </Button>
          )}
        </div>
      )}
      {status === "unsupported" && <p className="mod-section__intro">{t("section.unsupported")}</p>}
      {status === "error" && (
        <div className="mod-banner" role="alert">
          <div className="mod-banner__text">{t("section.loadFailed", { error: error ?? "" })}</div>
          <Button size="sm" onClick={() => void loadModules()}>
            {t("section.retry")}
          </Button>
        </div>
      )}
      {(status === "idle" || status === "loading") && <p className="mod-section__intro">{t("section.loading")}</p>}
      <SettingGroup title={t("section.builtinTitle")}>
        <p className="mod-section__intro">{t("section.coreNote")}</p>
        {renderRows(builtins)}
      </SettingGroup>
      {status === "ready" && (
        <SettingGroup title={t("section.externalTitle")}>
          <div className="mod-section__toolbar">
            <p className="mod-section__intro">{t("section.externalIntro")}</p>
            <Button size="sm" variant="primary" leftIcon={<PackagePlus size={14} />} onClick={() => setInstalling(true)}>
              {t("install.open")}
            </Button>
          </div>
          {externals.length === 0 ? <p className="mod-section__intro">{t("section.externalEmpty")}</p> : renderRows(externals)}
        </SettingGroup>
      )}
      {installing && <InstallModuleDialog onClose={() => setInstalling(false)} />}
      {logsFor && <ModuleLogsDialog moduleId={logsFor.id} name={moduleName(logsFor.id, logsFor)} onClose={() => setLogsFor(null)} />}
      {dialog}
    </div>
  );
}
