/**
 * Translation resources, auto-discovered from `src/locales/<lang>/<namespace>.json`.
 *
 * Adding a namespace = adding `locales/en/<ns>.json` + `locales/ru/<ns>.json`
 * (+ a one-line type file in `i18n/namespaces/<ns>.ts`). Nothing here needs
 * editing: each language is one lazily loaded chunk (`bundles/<lang>.ts`
 * globs every JSON file of the language), so the startup code carries no
 * translations and only the UI language is downloaded before the first paint.
 * Adding a language = a `bundles/<lang>.ts` file + an entry in `LOADERS`.
 */
import type { ResourceLanguage } from "i18next";

/** Languages the UI ships in. English is the source language (and the key source). */
export const SUPPORTED_LANGUAGES = ["en", "ru"] as const;
export type UiLanguage = (typeof SUPPORTED_LANGUAGES)[number];
export const SOURCE_LANGUAGE: UiLanguage = "en";

type Json = Record<string, unknown>;

/** Every namespace of one language: `{ ns → json }`. */
export type LanguageBundle = ResourceLanguage;

type BundleModule = { default: Readonly<Record<string, Json>> };

/** One dynamic import per language (Vite emits one chunk each). */
const LOADERS: Record<UiLanguage, () => Promise<BundleModule>> = {
  en: () => import("./bundles/en"),
  ru: () => import("./bundles/ru"),
};

function parseNamespace(path: string): string | null {
  const m = /\/([^/]+)\.json$/.exec(path);
  return m?.[1] ?? null;
}

/** `{ path → json }` of one language's files → `{ ns → json }`. */
export function bundleFromFiles(files: Readonly<Record<string, Json>>): LanguageBundle {
  const out: LanguageBundle = {};
  for (const [path, json] of Object.entries(files)) {
    const ns = parseNamespace(path);
    if (ns) out[ns] = json;
  }
  return out;
}

/** Downloads (once per call site; callers cache) every namespace of `lng`. */
export async function loadLanguageBundle(lng: UiLanguage): Promise<LanguageBundle> {
  const mod = await LOADERS[lng]();
  return bundleFromFiles(mod.default);
}
