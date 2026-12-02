/**
 * Orkestr UI internationalisation (i18next + react-i18next).
 *
 * - Resources: `src/locales/<lang>/<namespace>.json`, one lazily loaded chunk per
 *   language (see `resources.ts`); `i18nReady` resolves once the UI language is in.
 * - Keys are type-checked against the English files (`namespaces/<ns>.ts`).
 * - React: `const { t } = useT("shell")`; outside React: `t("shell:rail.label")`.
 * - Registries (commands, panels, settings sections) use getters so titles
 *   are re-read on every render: `get title() { return t("shell:commands.x"); }`.
 * - Formatting: `useFormat()` / `format.ts` (Intl-based numbers, money, dates,
 *   relative time, bytes, durations) and i18next formatters inside strings:
 *   `{{size, bytes}}`, `{{ms, duration}}`, `{{amount, usd}}`, `{{ts, relative}}`.
 *
 * See docs/i18n/README.md and the glossary in docs/i18n/glossary.md.
 */
import i18n from "i18next";
import { useEffect, useMemo, useState } from "react";
import { initReactI18next, useTranslation } from "react-i18next";

import { formatBytes, formatCurrency, formatDuration, formatRelativeTime, formattersFor, type Formatters } from "./format";
import { loadLanguageBundle, SOURCE_LANGUAGE, SUPPORTED_LANGUAGES, type UiLanguage } from "./resources";

export { SUPPORTED_LANGUAGES, type UiLanguage } from "./resources";
export * from "./format";

/** The stored preference (`AppSettings.language`). */
export type LanguagePreference = UiLanguage | "system";

export const LANGUAGE_STORAGE_KEY = "orkestr.language";

export function isUiLanguage(value: string | null | undefined): value is UiLanguage {
  return (SUPPORTED_LANGUAGES as readonly string[]).includes(value ?? "");
}

/**
 * The OS / browser language mapped to a supported one: Russian when the
 * system prefers Russian, otherwise English.
 */
export function systemLanguage(languages?: readonly string[]): UiLanguage {
  const list =
    languages ??
    (typeof navigator === "undefined" ? [] : navigator.languages?.length ? navigator.languages : [navigator.language]);
  for (const tag of list) {
    const primary = (tag ?? "").toLowerCase().split("-")[0];
    if (isUiLanguage(primary)) return primary;
  }
  return SOURCE_LANGUAGE;
}

/** Resolves a stored preference (`ru`, `en`, `system`, or an unknown tag) to a UI language. */
export function resolveLanguage(preference: string | null | undefined, languages?: readonly string[]): UiLanguage {
  const primary = (preference ?? "").toLowerCase().split("-")[0];
  return isUiLanguage(primary) ? primary : systemLanguage(languages);
}

/** Normalises a stored value to a preference (`de` etc. → `system`). */
export function toPreference(value: string | null | undefined): LanguagePreference {
  return isUiLanguage(value) ? value : "system";
}

function readCachedPreference(): string | null {
  try {
    return window.localStorage.getItem(LANGUAGE_STORAGE_KEY);
  } catch {
    return null;
  }
}

function writeCachedPreference(pref: LanguagePreference): void {
  try {
    window.localStorage.setItem(LANGUAGE_STORAGE_KEY, pref);
  } catch {
    /* storage unavailable */
  }
}

/** Languages whose namespaces are in the i18next store. */
const loadedLanguages = new Set<UiLanguage>();
const loadingLanguages = new Map<UiLanguage, Promise<void>>();

/**
 * Downloads a language's chunk (once) and adds its namespaces to i18next.
 * `i18n.changeLanguage` waits for it, so switching never shows raw keys.
 */
export function ensureLanguage(lng: UiLanguage): Promise<void> {
  if (loadedLanguages.has(lng)) return Promise.resolve();
  let pending = loadingLanguages.get(lng);
  if (!pending) {
    pending = loadLanguageBundle(lng).then((bundle) => {
      for (const [ns, data] of Object.entries(bundle)) i18n.addResourceBundle(lng, ns, data, true, true);
      loadedLanguages.add(lng);
    });
    loadingLanguages.set(lng, pending);
    pending.catch(() => loadingLanguages.delete(lng));
  }
  return pending;
}

/** Whether a language's namespaces are loaded (tests, diagnostics). */
export function isLanguageLoaded(lng: UiLanguage): boolean {
  return loadedLanguages.has(lng);
}

/**
 * Only the UI language is downloaded at start. Another language — the
 * fallback (English) for a key the UI language lacks, or a language asked for
 * explicitly (`t(key, { lng })`) — is fetched the first time a key is missing
 * in it; the UI then re-renders (`loaded`). Russian is complete
 * (`parity.test.ts`), so a Russian UI normally never loads English.
 */
function loadOnMiss(lngs: readonly string[]): void {
  for (const l of lngs) {
    if (!isUiLanguage(l) || loadedLanguages.has(l) || loadingLanguages.has(l)) continue;
    ensureLanguage(l)
      .then(() => i18n.emit("loaded", { [l]: Object.keys(i18n.store.data[l] ?? {}) }))
      .catch((e: unknown) => console.warn(`language ${l} failed to load`, e));
  }
}

/**
 * Loads every UI language (cross-language search, bilingual titles) once
 * `active`; `true` when they are all in (the component re-renders then).
 */
export function useAllLanguages(active = true): boolean {
  const [ready, setReady] = useState(() => SUPPORTED_LANGUAGES.every((l) => loadedLanguages.has(l)));
  useEffect(() => {
    if (ready || !active) return;
    let live = true;
    Promise.all(SUPPORTED_LANGUAGES.map(ensureLanguage))
      .then(() => live && setReady(true))
      .catch((e: unknown) => console.warn("languages failed to load", e));
    return () => {
      live = false;
    };
  }, [ready, active]);
  return ready;
}

async function initI18n(): Promise<void> {
  // Before settings arrive: last preference seen on this machine, else the system language.
  const lng = resolveLanguage(typeof window === "undefined" ? null : readCachedPreference());
  const bundle = await loadLanguageBundle(lng);
  await i18n.use(initReactI18next).init({
    resources: { [lng]: bundle },
    lng,
    fallbackLng: SOURCE_LANGUAGE,
    supportedLngs: [...SUPPORTED_LANGUAGES],
    ns: Object.keys(bundle).sort(),
    defaultNS: "common",
    fallbackNS: "common",
    // `{{addr}}`: the Jarvis form of address (", сэр" / ""), kept current by features/jarvis/persona.ts
    interpolation: { escapeValue: false, defaultVariables: { addr: "" } },
    returnNull: false,
    initAsync: false,
    // A key missing in a language that is not loaded yet pulls that language in.
    saveMissing: true,
    saveMissingTo: "all",
    missingKeyHandler: (lngs) => loadOnMiss(lngs),
    react: { useSuspense: false, bindI18n: "languageChanged loaded" },
  });
  loadedLanguages.add(lng);
  // Every switch (also a direct `i18n.changeLanguage`) loads the language first.
  const change = i18n.changeLanguage.bind(i18n);
  // A loaded language switches synchronously, as before the split.
  i18n.changeLanguage = ((next?: string, callback?: Parameters<typeof change>[1]) => {
    const target = next ? resolveLanguage(next) : null;
    if (!target || loadedLanguages.has(target)) return change(next, callback);
    return ensureLanguage(target).then(() => change(next, callback));
  }) as typeof i18n.changeLanguage;
  // Formatters usable inside strings: "{{size, bytes}}", "{{ms, duration}}", "{{amount, usd}}", "{{ts, relative}}".
  i18n.services.formatter?.add("bytes", (value: number, l) => formatBytes(value, l));
  i18n.services.formatter?.add("duration", (value: number, l) => formatDuration(value, l));
  i18n.services.formatter?.add("usd", (value: number, l) => formatCurrency(value, "USD", l));
  i18n.services.formatter?.add("relative", (value: string | number | Date, l) => formatRelativeTime(value, Date.now(), l));
}

/**
 * Resolves once the UI language is loaded and i18next is initialised. The
 * app renders after it (`main.tsx`), so the first paint never shows raw keys.
 */
export const i18nReady: Promise<void> = initI18n();

export { i18n };

/** Global `t` for non-React code (stores, registries, notifications). Keys use `ns:key`. */
export const t: typeof i18n.t = i18n.t.bind(i18n) as typeof i18n.t;

/** The current UI language. */
export function currentLanguage(): UiLanguage {
  return resolveLanguage(i18n.resolvedLanguage ?? i18n.language);
}

/** `useTranslation` for one or more namespaces (type-safe keys, re-renders on language change). */
export const useT = useTranslation;

/** The current UI language (re-renders on change). */
export function useLanguage(): UiLanguage {
  const { i18n: inst } = useTranslation();
  return resolveLanguage(inst.resolvedLanguage ?? inst.language);
}

/** Locale-aware formatters bound to the current language (re-renders on change). */
export function useFormat(): Formatters {
  const lng = useLanguage();
  return useMemo(() => formattersFor(lng), [lng]);
}

type LanguageListener = (lng: UiLanguage) => void;
const listeners = new Set<LanguageListener>();

/**
 * Side effects of a language change that live outside i18next (html `lang`,
 * native tray menu, design-system defaults). Registered by the app shell.
 */
export function onLanguageApplied(listener: LanguageListener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

let currentPreference: LanguagePreference = toPreference(typeof window === "undefined" ? null : readCachedPreference());

/** The preference last applied (`system` until settings say otherwise). */
export function languagePreference(): LanguagePreference {
  return currentPreference;
}

/**
 * Applies a preference live (no reload): resolves `system`, switches i18next,
 * remembers it locally for the next start and notifies listeners. Persisting
 * to the core (`settings.update`) is the caller's job.
 */
export async function applyLanguagePreference(preference: string | null | undefined): Promise<UiLanguage> {
  currentPreference = toPreference(preference);
  writeCachedPreference(currentPreference);
  const lng = resolveLanguage(currentPreference);
  if (i18n.language !== lng) await i18n.changeLanguage(lng);
  for (const l of listeners) {
    try {
      l(lng);
    } catch (e) {
      console.warn("language listener failed", e);
    }
  }
  return lng;
}
