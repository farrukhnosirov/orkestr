/**
 * Where module pages come from. The desktop shell serves the installed
 * module's `ui/` folder on the `orkestr-module` scheme
 * (`src-tauri/src/module_scheme.rs`) with a strict per-module CSP
 * (scripts/styles only from that module's own path, no network, no frames,
 * no inline scripts) plus `sandbox allow-scripts`. The iframe itself is
 * `sandbox="allow-scripts"` too: opaque origin, no Tauri IPC, no app storage.
 */
import type { ModuleManifest, ModuleView } from "@orkestr/module-sdk";

import { readThemeTokens } from "../dashboards/frame";

/** Exact sandbox tokens of a module iframe (never add `allow-same-origin`). */
export const MODULE_SANDBOX = "allow-scripts";
/** Scheme name (mirrors `module_scheme::SCHEME`). */
export const MODULE_SCHEME = "orkestr-module";

/** Whether the webview serves custom schemes as `http://<scheme>.localhost` (Windows / Android). */
function usesLocalhostScheme(): boolean {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  return /Windows|Android/i.test(ua);
}

/** URL of `entry` (relative to the module's `ui/` folder). */
export function moduleFrameUrl(moduleId: string, entry: string, localhostStyle: boolean = usesLocalhostScheme()): string {
  const path = entry.split("/").map(encodeURIComponent).join("/");
  const id = encodeURIComponent(moduleId);
  return localhostStyle ? `http://${MODULE_SCHEME}.localhost/${id}/${path}` : `${MODULE_SCHEME}://localhost/${id}/${path}`;
}

/** Entry page of a view, or null when the manifest has none. */
export function entryOf(manifest: Pick<ModuleManifest, "ui" | "contributes">, view: ModuleView): string | null {
  if (view.kind === "settings") return manifest.contributes.settings.find((s) => s.id === view.id)?.entry ?? null;
  const panel = manifest.contributes.panels.find((p) => p.id === view.id);
  if (!panel) return null;
  return panel.entry ?? manifest.ui?.entry ?? null;
}

/** Current theme for the bridge: `--ok-*` tokens + light / dark. */
export function currentTheme(root: Element = document.documentElement): { theme: Record<string, string>; colorScheme: "dark" | "light" } {
  const scheme = getComputedStyle(root).colorScheme || "";
  return { theme: readThemeTokens(root), colorScheme: /\blight\b/.test(scheme) && !/\bdark\b/.test(scheme) ? "light" : "dark" };
}
