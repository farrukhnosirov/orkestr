/**
 * Every namespace of the `ru` UI language in one chunk, loaded on demand by
 * `../resources.ts` (never part of the startup bundle).
 */
const files = import.meta.glob<Record<string, unknown>>("../../locales/ru/*.json", { eager: true, import: "default" });

export default files;
