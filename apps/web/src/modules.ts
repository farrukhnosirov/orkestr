/**
 * Orkestr 2.0 modules in the web client: which RPC areas the core has
 * switched off (`modules.list`, live `ModulesChanged`), and the translated
 * `module_disabled` error.
 *
 * Fail-open: until the list is known, against an older core without
 * `modules.*`, or when the list cannot be loaded, everything counts as enabled.
 */
import type { ModuleInfo } from "@orkestr/protocol";
import { TOPIC_GLOBAL } from "@orkestr/protocol";
import type { TFunction } from "i18next";
import { useEffect, useState } from "react";

import { type RemoteClient, errorCode } from "./remote";

/** Whether `area` (`area` of `area.verb`) is served: no disabled module owns it. */
export function areaEnabled(area: string, modules: readonly ModuleInfo[] | null): boolean {
  if (!modules) return true;
  return !modules.some((m) => !m.enabled && m.areas.includes(area));
}

/** Whether every area in `areas` is served. */
export function areasEnabled(areas: readonly string[], modules: readonly ModuleInfo[] | null): boolean {
  return areas.every((a) => areaEnabled(a, modules));
}

/** Module list of the core (null = unknown / older core: all enabled). */
export function useModules(client: RemoteClient): ModuleInfo[] | null {
  const [modules, setModules] = useState<ModuleInfo[] | null>(null);
  useEffect(() => {
    let alive = true;
    client.call("modules.list", {}).then(
      (r) => alive && setModules(r.modules),
      () => alive && setModules(null),
    );
    const off = client.subscribe([TOPIC_GLOBAL], (ev) => {
      if (ev.kind === "ModulesChanged") setModules(ev.payload.modules);
    });
    return () => {
      alive = false;
      off();
    };
  }, [client]);
  return modules;
}

/** Id of the disabled module of a `module_disabled` error (`data.module`), else null. */
export function disabledModule(e: unknown): string | null {
  if (errorCode(e) !== "module_disabled") return null;
  const data = (e as { data?: { module?: unknown } | null }).data;
  return typeof data?.module === "string" ? data.module : "";
}

/** Display name of a module: built-ins are translated, others show their id. */
export function moduleName(t: TFunction, id: string): string {
  return t(`modules.${id}`, { defaultValue: id });
}

/** Translated text of an RPC / gateway error (`module_disabled` names the module). */
export function errorText(t: TFunction, e: unknown): string {
  const id = disabledModule(e);
  if (id === "") return t("errors.module_disabled_unknown");
  if (id !== null) return t("errors.module_disabled", { name: moduleName(t, id) });
  return t(`errors.${errorCode(e)}`, { defaultValue: t("errors.internal") });
}
