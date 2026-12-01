/**
 * Orkestr 2.0 modules: a call into a module switched off on the computer
 * fails with `module_disabled` and `data.module` = its id. The UI keeps
 * errors as `errors.<code>` strings, so the id travels in the code itself:
 * `module_disabled:<id>` (see `errorText` in i18n).
 */
export const MODULE_DISABLED = "module_disabled";

/** `module_disabled:<id>` (or bare `module_disabled` without an id) for such errors, else null. */
export function moduleDisabledCode(e: unknown): string | null {
  const err = e as { code?: unknown; data?: { module?: unknown } | null } | null;
  if (err?.code !== MODULE_DISABLED) return null;
  const id = err.data?.module;
  return typeof id === "string" && id ? `${MODULE_DISABLED}:${id}` : MODULE_DISABLED;
}

/** The module id of a `module_disabled[:<id>]` code: "" without an id, null for other codes. */
export function disabledModuleOfCode(code: string): string | null {
  if (code === MODULE_DISABLED) return "";
  return code.startsWith(`${MODULE_DISABLED}:`) ? code.slice(MODULE_DISABLED.length + 1) : null;
}
