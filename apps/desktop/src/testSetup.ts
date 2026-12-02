/**
 * Vitest setup: translations load lazily (one chunk per language, see
 * `i18n/resources.ts`), so tests wait for the UI language like `main.tsx`
 * does before rendering, and load the other languages up front: tests read
 * texts in any language synchronously (`t(key, { lng })`, `getFixedT`),
 * which the app does only after `ensureLanguage` / `useAllLanguages`.
 */
import { ensureLanguage, i18nReady, SUPPORTED_LANGUAGES } from "./i18n";

await i18nReady;
await Promise.all(SUPPORTED_LANGUAGES.map(ensureLanguage));
