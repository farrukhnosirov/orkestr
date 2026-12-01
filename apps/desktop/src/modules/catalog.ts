/**
 * Module catalogue of the desktop UI (Orkestr 2.0): the single place that
 * says which optional module owns which piece of UI. Panels, palette
 * commands, settings sections, voice targets, floating windows and event
 * notifications are looked up here; anything not listed belongs to the
 * always-on core.
 *
 * Pure (no store, no React): safe to import from registries and tests.
 */

/** Built-in optional modules (ids of the core's module catalogue). */
export const BUILTIN_MODULE_IDS = [
  "claudeCode",
  "codex",
  "computer",
  "voice",
  "vscode",
  "editorExtensions",
  "deploy",
  "monitor",
  "detective",
  "remote",
  "sync",
  "cluster",
  "plugins",
  "marketplace",
  "dashboards",
  "architecture",
  "benchmarks",
] as const;

export type BuiltinModuleId = (typeof BUILTIN_MODULE_IDS)[number];

/**
 * Module requirement of a UI element: one module id, or a list meaning
 * "available while any of them is enabled" (Settings → Remote & Sync).
 */
export type ModuleRequirement = BuiltinModuleId | readonly BuiltinModuleId[];

export function isBuiltinModuleId(id: string): id is BuiltinModuleId {
  return (BUILTIN_MODULE_IDS as readonly string[]).includes(id);
}

/** Dockable panels (`panels/registry.ts` ids) → module. */
export const PANEL_MODULES: Readonly<Record<string, BuiltinModuleId>> = {
  architecture: "architecture",
  deployments: "deploy",
  monitoring: "monitor",
  vscode: "vscode",
  extensions: "editorExtensions",
  claudeCode: "claudeCode",
  codex: "codex",
  nodes: "cluster",
  marketplace: "marketplace",
  dashboards: "dashboards",
  bugDetective: "detective",
};

/** Settings sections (`features/settings/sections.ts` ids) → module. */
export const SETTINGS_SECTION_MODULES: Readonly<Record<string, ModuleRequirement>> = {
  voice: "voice",
  // UI sounds live in the voice config (`voice.getConfig`).
  sound: "voice",
  jarvis: "voice",
  orb: "voice",
  assistant: "computer",
  cursor: "computer",
  vscode: "vscode",
  editor: "editorExtensions",
  remoteSync: ["remote", "sync"],
};

/** Palette / shortcut commands with an exact id → module. */
const COMMAND_IDS: Readonly<Record<string, BuiltinModuleId>> = {
  "orkestr.askClaude": "claudeCode",
  "orkestr.openInVsCode": "vscode",
  "extensions.open": "editorExtensions",
};

/** Palette / shortcut commands by id prefix (`<prefix>.<verb>`) → module. */
const COMMAND_PREFIXES: Readonly<Record<string, BuiltinModuleId>> = {
  claudeCode: "claudeCode",
  codex: "codex",
  assistant: "computer",
  cursor: "computer",
  voice: "voice",
  jarvis: "voice",
  orb: "voice",
  vscode: "vscode",
};

/**
 * Floating windows / background features → module. The HUD window is core
 * (it works without voice); only its voice slot follows `voice`.
 */
export const FEATURE_MODULES = {
  voice: "voice",
  jarvis: "voice",
  orb: "voice",
  cursor: "computer",
  assistant: "computer",
  remote: "remote",
  sync: "sync",
  plugins: "plugins",
  benchmarks: "benchmarks",
} as const satisfies Readonly<Record<string, BuiltinModuleId>>;

export type FeatureId = keyof typeof FEATURE_MODULES;

/** Core event kinds turned into notifications → module (their alerts are hidden with it). */
export const EVENT_MODULES: Readonly<Record<string, BuiltinModuleId>> = {
  NodeOffline: "cluster",
};

/**
 * RPC areas → module (mirror of the core's catalogue,
 * `crates/protocol/src/methods/modules.rs`; `catalog.generated.test.ts`
 * checks it against the generated `moduleCatalog.json`). Used for UI that
 * declares the methods it needs (Mission Control widgets).
 */
export const AREA_MODULES: Readonly<Record<string, BuiltinModuleId>> = {
  claudeCode: "claudeCode",
  claudeEngine: "claudeCode",
  codex: "codex",
  engines: "codex",
  computer: "computer",
  voice: "voice",
  jarvis: "voice",
  vscode: "vscode",
  extensions: "editorExtensions",
  lsp: "editorExtensions",
  deploy: "deploy",
  environments: "deploy",
  monitor: "monitor",
  detective: "detective",
  remote: "remote",
  devices: "remote",
  push: "remote",
  sync: "sync",
  node: "cluster",
  jobs: "cluster",
  plugins: "plugins",
  widgets: "plugins",
  marketplace: "marketplace",
  // `dashboard.*` (Mission Control snapshot) is core; only the Dashboards panel's area is optional.
  dashboards: "dashboards",
  architecture: "architecture",
  benchmarks: "benchmarks",
};

/** Single methods owned by a module outside its areas (cluster management on `nodes.*` / `models.*`). */
export const METHOD_MODULES: Readonly<Record<string, BuiltinModuleId>> = {
  "nodes.enroll": "cluster",
  "nodes.revoke": "cluster",
  "nodes.drain": "cluster",
  "nodes.setPolicy": "cluster",
  "models.distribute": "cluster",
};

/** Module owning an RPC method (`area.verb`); undefined = core. */
export function moduleOfMethod(method: string): BuiltinModuleId | undefined {
  return METHOD_MODULES[method] ?? AREA_MODULES[method.split(".")[0] ?? ""];
}

/** Modules a set of methods needs (deduplicated, catalogue order). */
export function modulesOfMethods(methods: readonly string[]): BuiltinModuleId[] {
  const set = new Set(methods.map(moduleOfMethod).filter((m): m is BuiltinModuleId => m !== undefined));
  return BUILTIN_MODULE_IDS.filter((id) => set.has(id));
}

/** Module owning a panel; undefined = core. */
export function moduleOfPanel(panelId: string): BuiltinModuleId | undefined {
  return PANEL_MODULES[panelId];
}

/** Module owning a command; undefined = core. `panel.open.<id>` follows the panel. */
export function moduleOfCommand(commandId: string): BuiltinModuleId | undefined {
  const exact = COMMAND_IDS[commandId];
  if (exact) return exact;
  if (commandId.startsWith("panel.open.")) return moduleOfPanel(commandId.slice("panel.open.".length));
  const dot = commandId.indexOf(".");
  return dot > 0 ? COMMAND_PREFIXES[commandId.slice(0, dot)] : undefined;
}

/** Module(s) owning a settings section; undefined = core. */
export function moduleOfSettingsSection(sectionId: string): ModuleRequirement | undefined {
  return SETTINGS_SECTION_MODULES[sectionId];
}

/** Module owning a feature / floating window. */
export function moduleOfFeature(feature: FeatureId): BuiltinModuleId {
  return FEATURE_MODULES[feature];
}

/** Module owning an event kind's notification; undefined = core. */
export function moduleOfEvent(kind: string): BuiltinModuleId | undefined {
  return EVENT_MODULES[kind];
}
