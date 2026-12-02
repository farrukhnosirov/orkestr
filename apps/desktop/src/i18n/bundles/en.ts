/**
 * Every namespace of the `en` UI language in one chunk, loaded on demand by
 * `../resources.ts` (never part of the startup bundle).
 */
const files = import.meta.glob<Record<string, unknown>>("../../locales/en/*.json", { eager: true, import: "default" });

export default files;
