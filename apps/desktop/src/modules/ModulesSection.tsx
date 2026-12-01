/**
 * Settings → Modules (Orkestr 2.0): built-in and external modules with
 * on/off switches, state, dependencies, a themed confirmation before a
 * cascading disable and a "restart required" banner.
 */
import { OrkestrError } from "@orkestr/client";
import type { ModuleInfo, ModuleState } from "@orkestr/protocol";
import { Badge, Button, type Tone } from "@orkestr/ui";
import { RotateCcw } from "lucide-react";
import { useState } from "react";

import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { SettingGroup, SettingRow, Switch } from "../features/settings/controls";
import { shellControls } from "../lib/tauri";
import { useConfirm } from "../panels/confirm";
import { BUILTIN_MODULE_IDS } from "./catalog";
import { moduleDescription, moduleName } from "./names";
import { loadModules, setModuleEnabled, useModulesStore } from "./store";
import "./modules.css";

const STATE_TONE: Record<ModuleState, Tone> = {
  running: "success",
  stopped: "neutral",
  disabled: "neutral",
  failed: "danger",
  restartRequired: "warning",
};

/**
 * RPC that uninstalls an external module. Not in the protocol yet (module
 * host, package D): while null the "Remove" button stays hidden.
 */
const EXTERNAL_REMOVE_METHOD: string | null = null;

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
}: {
  info: ModuleInfo;
  all: readonly ModuleInfo[];
  busy: boolean;
  readOnly: boolean;
  onToggle: (info: ModuleInfo, next: boolean) => void;
}) {
  const { t } = useT("modules");
  const name = moduleName(info.id, info);
  const description = moduleDescription(info.id, info);
  const names = (ids: readonly string[]) => ids.map((id) => moduleName(id, all.find((m) => m.id === id))).join(", ");
  return (
    <SettingRow
      title={
        <span className="mod-row__title">
          {name}
          {!readOnly && <Badge tone={STATE_TONE[info.state]}>{t(`state.${info.state}`)}</Badge>}
          {info.kind === "external" && <Badge tone="violet">{t("section.external")}</Badge>}
          {info.kind === "external" && info.version && <Badge>{t("section.version", { version: info.version })}</Badge>}
        </span>
      }
      description={
        <span className="mod-row__meta">
          {description && <span>{description}</span>}
          {info.requires.length > 0 && <span className="mod-row__deps">{t("section.requires", { list: names(info.requires) })}</span>}
          {info.requiredBy.length > 0 && <span className="mod-row__deps">{t("section.requiredBy", { list: names(info.requiredBy) })}</span>}
          {info.error && <span className="mod-row__error">{t("section.error", { error: info.error })}</span>}
        </span>
      }
    >
      <span className="mod-row__controls">
        {info.kind === "external" && EXTERNAL_REMOVE_METHOD !== null && (
          <Button size="sm" variant="ghost" disabled>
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
  const restartFlag = useModulesStore((s) => s.restartRequired);
  const error = useModulesStore((s) => s.error);
  const [busy, setBusy] = useState<string | null>(null);
  const { confirm, dialog } = useConfirm();

  const readOnly = status !== "ready";
  const rows = status === "ready" ? modules : catalogueRows();
  const builtins = orderBuiltins(rows);
  const externals = rows.filter((m) => m.kind === "external");
  const restart = restartFlag || modules.some((m) => m.state === "restartRequired");
  const canRestart = shellControls.canRestart();
  const [restarting, setRestarting] = useState(false);

  const restartApp = async () => {
    if (restarting) return;
    const ok = await confirm({
      title: t("restart.confirmTitle"),
      message: t("restart.confirmBody"),
      confirmLabel: t("restart.confirm"),
      tone: "warning",
    });
    if (!ok) return;
    setRestarting(true);
    try {
      await shellControls.restart();
    } catch (e) {
      setRestarting(false);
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

  const renderRows = (list: readonly ModuleInfo[]) =>
    list.map((m) => (
      <ModuleRow key={m.id} info={m} all={rows} busy={busy === m.id} readOnly={readOnly} onToggle={(i, n) => void toggle(i, n)} />
    ));

  return (
    <div className="mod-section">
      <p className="mod-section__intro">{t("section.intro")}</p>
      {restart && (
        <div className="mod-banner" role="status">
          <RotateCcw size={16} aria-hidden="true" />
          <div className="mod-banner__text">
            <div className="mod-banner__title">{t("restart.title")}</div>
            <div>{canRestart ? t("restart.bodyNative") : t("restart.body")}</div>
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
          {externals.length === 0 ? <p className="mod-section__intro">{t("section.externalEmpty")}</p> : renderRows(externals)}
        </SettingGroup>
      )}
      {dialog}
    </div>
  );
}
