/**
 * User-facing module actions shared by the shell: enable a module from a
 * "module disabled" placeholder / toast, and the global `module_disabled`
 * error report (a translated toast with an "Enable" button).
 */
import { disabledModuleOf } from "@orkestr/client";

import { t } from "../i18n";
import { describeError } from "../i18n/errors";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { moduleName } from "./names";
import type { BuiltinModuleId } from "./catalog";
import { quarantineReason } from "./external";
import { modulesApi } from "./externalApi";
import { isModuleEnabled, loadModules, moduleInfo, setModuleEnabled, useModulesStore } from "./store";

/** Enables a module (with its requirements) and reports the outcome. Returns whether it worked. */
export async function enableModule(id: string): Promise<boolean> {
  const notify = useNotificationsStore.getState().notify;
  try {
    const r = await setModuleEnabled(id, true, false);
    if (r.restartRequired) notify("Warning", t("modules:toast.enabledRestart", { name: moduleName(id) }), t("modules:restart.body"));
    else notify("Success", t("modules:toast.enabled", { name: moduleName(id) }));
    return true;
  } catch (e) {
    notify("Error", t("modules:toast.enableFailed", { name: moduleName(id) }), describeError(e));
    return false;
  }
}

/**
 * Starts an external module's backend again — after a stop, a failure or a
 * quarantine (the user's explicit start lifts the quarantine). A disabled
 * module is enabled instead (that starts it). Returns whether it worked.
 */
export async function restartExternalModule(id: string): Promise<boolean> {
  const info = moduleInfo(id);
  if (!info?.enabled) return enableModule(id);
  const notify = useNotificationsStore.getState().notify;
  const quarantined = quarantineReason(info) !== null;
  try {
    await modulesApi.start(id);
    await loadModules();
    notify("Success", t(quarantined ? "modules:toast.reenabled" : "modules:toast.started", { name: moduleName(id) }));
    return true;
  } catch (e) {
    notify("Error", t("modules:toast.startFailed", { name: moduleName(id) }), describeError(e));
    return false;
  }
}

/** Translated "Module «X» is disabled" for a `module_disabled` error, else null. */
export function moduleDisabledMessage(e: unknown): string | null {
  const id = disabledModuleOf(e);
  if (id === null) return null;
  return id ? t("modules:disabled.message", { name: moduleName(id) }) : t("modules:disabled.messageUnknown");
}

/** Modules already reported since they were last seen enabled (background calls fail in bursts). */
const reported = new Set<string>();
let offWatch: (() => void) | null = null;

/** Forgets a module's report once it is enabled again (a later failure reports anew). */
function watchReEnabled(): void {
  if (offWatch) return;
  offWatch = useModulesStore.subscribe((s) => {
    for (const id of [...reported]) if (isModuleEnabled(id as BuiltinModuleId, s) && s.modules.some((m) => m.id === id)) reported.delete(id);
  });
}

/**
 * Global handler of `module_disabled` (wired as the client's `onCallError`):
 * a toast «Module «X» is disabled» with an "Enable" button — once per module
 * until it is enabled again. Other errors are left to their callers.
 * Returns whether a toast was shown.
 */
export function reportModuleDisabled(e: unknown): boolean {
  const id = disabledModuleOf(e);
  if (id === null || reported.has(id)) return false;
  reported.add(id);
  watchReEnabled();
  const title = moduleDisabledMessage(e) ?? "";
  const notify = useNotificationsStore.getState().notify;
  if (!id) {
    notify("Warning", title);
    return true;
  }
  notify("Warning", title, t("modules:disabled.hint"), {
    label: t("modules:actions.enable"),
    run: () => void enableModule(id),
  });
  return true;
}

/** Test helper. */
export function resetModuleReportsForTests(): void {
  reported.clear();
  offWatch?.();
  offWatch = null;
}
