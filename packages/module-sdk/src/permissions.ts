/**
 * Module permission matching — mirrors `orkestr_module_host::manifest`
 * (`FORBIDDEN_AREAS`, `check_method_pattern`, `method_matches`) and
 * `tokens::ModuleGrant::check_method`. Used by the desktop iframe bridge; the
 * core re-checks every backend call with the Rust version, so a drift here
 * can only refuse more, never leak.
 */
import type { LocalizedText, ModulePermission } from "./manifest";

/** RPC areas a module can never use. */
export const FORBIDDEN_AREAS: ReadonlySet<string> = new Set([
  "modules",
  "secrets",
  "permissions",
  "approvals",
  "remote",
  "devices",
  "push",
  "sync",
  "plugins",
  "marketplace",
  "extensions",
  "node",
  "nodes",
  "auth",
]);

const IDENT = /^[A-Za-z][A-Za-z0-9]{0,63}$/;

/** Whether `pattern` is `area.method` / `area.*` with an allowed area. */
export function isValidMethodPattern(pattern: string): boolean {
  const dot = pattern.indexOf(".");
  if (dot < 0) return false;
  const area = pattern.slice(0, dot);
  const verb = pattern.slice(dot + 1);
  return IDENT.test(area) && (verb === "*" || IDENT.test(verb)) && !FORBIDDEN_AREAS.has(area);
}

/** Whether a (valid) pattern covers `method`. */
export function methodMatches(pattern: string, method: string): boolean {
  if (pattern.endsWith(".*")) {
    const area = pattern.slice(0, -2);
    const dot = method.indexOf(".");
    return dot > 0 && method.slice(0, dot) === area && dot < method.length - 1;
  }
  return pattern === method;
}

/** Classifies a method: Read-class and not local-only/privileged → `"read"`; usable write → `"write"`; else `"denied"`. */
export type MethodClassifier = (method: string) => "read" | "write" | "denied";

/** Why a call is refused, or `null` when the permissions allow it. */
export function methodViolation(
  permissions: readonly ModulePermission[],
  method: string,
  classify: MethodClassifier,
): string | null {
  const dot = method.indexOf(".");
  if (dot <= 0 || !IDENT.test(method.slice(0, dot)) || !IDENT.test(method.slice(dot + 1))) {
    return `"${method}" is not a method name`;
  }
  if (FORBIDDEN_AREAS.has(method.slice(0, dot))) return `the "${method.slice(0, dot)}" area is not available to modules`;
  const cls = classify(method);
  if (cls === "denied") return `${method} is not available to modules`;
  const scopes = (cap: ModulePermission["capability"]) =>
    permissions.filter((p) => p.capability === cap && typeof p.scope === "string").map((p) => p.scope as string);
  if (scopes("rpcWrite").some((p) => methodMatches(p, method))) return null;
  if (cls === "read" && scopes("rpcRead").some((p) => methodMatches(p, method))) return null;
  return `the module has no permission for ${method}`;
}

/** Whether events of `kind` are granted. */
export function eventAllowed(permissions: readonly ModulePermission[], kind: string): boolean {
  return permissions.some((p) => p.capability === "events" && (p.scope === "*" || p.scope === kind));
}

/** Whether the module may show notifications. */
export function notificationsAllowed(permissions: readonly ModulePermission[]): boolean {
  return permissions.some((p) => p.capability === "notifications");
}

/** Text of a {@link LocalizedText} for `lang` (then `en`, then any). */
export function localized(text: LocalizedText, lang: string): string {
  if (typeof text === "string") return text;
  const base = lang.split("-")[0] ?? lang;
  return text[lang] ?? text[base] ?? text["en"] ?? Object.values(text)[0] ?? "";
}
