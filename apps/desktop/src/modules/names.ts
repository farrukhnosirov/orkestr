/** Localized names / descriptions of modules (built-in from i18n by id, external from `ModuleInfo`). */
import type { ModuleInfo } from "@orkestr/protocol";

import { i18n } from "../i18n";
import { isBuiltinModuleId } from "./catalog";
import { moduleInfo } from "./store";

// Keys are built from module ids at runtime; `modules.test.ts` checks every one exists.
const tr = (key: string, lng?: string): string => (i18n.t as unknown as (k: string, o?: { lng: string }) => string)(key, lng ? { lng } : undefined);

/** Display name of a module (falls back to its id). */
export function moduleName(id: string, info: ModuleInfo | undefined = moduleInfo(id), lng?: string): string {
  if (isBuiltinModuleId(id)) return tr(`modules:builtin.${id}.name`, lng);
  return info?.name?.trim() || id;
}

/** One-line description of a module ("" when unknown). */
export function moduleDescription(id: string, info: ModuleInfo | undefined = moduleInfo(id), lng?: string): string {
  if (isBuiltinModuleId(id)) return tr(`modules:builtin.${id}.description`, lng);
  return info?.description?.trim() ?? "";
}
