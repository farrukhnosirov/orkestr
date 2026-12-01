/**
 * Panel registry (§14). Every dockable panel is listed here exactly once; the
 * docking workspace, command palette and layout presets read from it.
 * Phase owners replace a placeholder component with the real panel in place.
 */
import {
  Activity,
  Bot,
  BrainCircuit,
  Bug,
  Code2,
  Coins,
  Database,
  FileCode,
  FolderTree,
  GitBranch,
  Globe,
  LayoutDashboard,
  LayoutGrid,
  ListTodo,
  Network,
  Puzzle,
  Rocket,
  ScrollText,
  Server,
  Sparkles,
  Sparkle,
  SquareTerminal,
  Store,
} from "lucide-react";
import { lazy } from "react";

import { externalPanels, findExternalPanel, isExternalDockId } from "../features/moduleHost/registry";
import { t } from "../i18n";
import { type BuiltinModuleId, moduleOfPanel } from "../modules/catalog";
import { isExternalActive } from "../modules/external";
import { isModuleEnabled, useModulesStore } from "../modules/store";
import type shellEn from "../locales/en/shell.json";
import { PLANNED_PHASE } from "./plannedPhases";
import type { PanelCategory, PanelDefinition, PanelIcon, PanelLoader } from "./types";

type PanelKey = keyof (typeof shellEn)["panels"];

/** Splits a localized comma-separated tag list. */
export function splitTags(text: string): string[] {
  return text
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

/**
 * Registry entry whose texts are localized getters (re-read on every render).
 * `summary` / `details` / `tags` feed the Window Library; the guard test
 * (`panels/library.test.ts`) requires them, a category and previews for every panel.
 *
 * Panel code is loaded on first render (`React.lazy`): a panel that is never
 * opened — in particular one of a disabled module — never enters the startup
 * bundle and never runs. The owning module comes from `modules/catalog.ts`.
 */
function panel(id: PanelKey, icon: PanelIcon, phase: number, load: PanelLoader, category: PanelCategory): PanelDefinition {
  const module: BuiltinModuleId | undefined = moduleOfPanel(id);
  return {
    id,
    icon,
    phase,
    component: lazy(load),
    load,
    category,
    ...(module ? { module } : {}),
    get summary() {
      return t(`windowLibrary:panels.${id}.summary`);
    },
    get details() {
      return t(`windowLibrary:panels.${id}.details`);
    },
    get tags() {
      return splitTags(t(`windowLibrary:panels.${id}.tags`));
    },
    get title() {
      return t(`shell:panels.${id}.title`);
    },
    get description() {
      return t(`shell:panels.${id}.description`);
    },
  };
}

export const PANELS: readonly PanelDefinition[] = [
  panel("manager", Sparkles, 0, () => import("./Manager"), "work"),
  panel("code", FileCode, 0, () => import("./Code"), "code"),
  panel("files", FolderTree, 0, () => import("./Files"), "code"),
  panel("terminal", SquareTerminal, 0, () => import("./Terminal"), "code"),
  panel("git", GitBranch, 0, () => import("./Git"), "code"),
  panel("agents", Bot, 0, () => import("./Agents"), "ai"),
  panel("tasks", ListTodo, 0, () => import("./Tasks"), "work"),
  panel("architecture", Network, 0, () => import("./Architecture"), "quality"),
  panel("browser", Globe, PLANNED_PHASE.browser, () => import("./Browser"), "ai"),
  panel("database", Database, PLANNED_PHASE.database, () => import("./Database"), "ops"),
  panel("logs", ScrollText, 0, () => import("./Logs"), "monitoring"),
  panel("deployments", Rocket, 0, () => import("./Deployments"), "ops"),
  panel("memory", BrainCircuit, 0, () => import("./Memory"), "ai"),
  panel("costs", Coins, 0, () => import("./Costs"), "monitoring"),
  // mission-control (Phase 3)
  panel("missionControl", LayoutDashboard, 0, () => import("./MissionControl"), "work"),
  panel("monitoring", Activity, 0, () => import("./Monitoring"), "monitoring"),
  // Embedded VS Code (VSCodium REH web server + Open VSX extensions).
  panel("vscode", Code2, 0, () => import("./VsCode"), "code"),
  // VS Code extensions for the native editor (ADR-0025)
  panel("extensions", Puzzle, 0, () => import("./Extensions"), "ecosystem"),
  // Claude Code chat (official `claude` CLI, stream-json)
  panel("claudeCode", Sparkle, 0, () => import("./ClaudeCode"), "ai"),
  // Codex chat (official `codex` CLI, ChatGPT subscription, ADR-0047)
  panel("codex", Bot, 0, () => import("./Codex"), "ai"),
  // multi-node (Phase 6): enrolled nodes, jobs, model distribution
  panel("nodes", Server, 0, () => import("./Nodes"), "ops"),
  // ecosystem (Phase 7): marketplace (WP2), dashboards (WP3), Bug Detective (WP6)
  panel("marketplace", Store, 0, () => import("./Marketplace"), "ecosystem"),
  panel("dashboards", LayoutGrid, 0, () => import("./Dashboards"), "work"),
  panel("bugDetective", Bug, 0, () => import("./BugDetective"), "quality"),
];

const BY_ID = new Map(PANELS.map((p) => [p.id, p]));

/**
 * Looks up a panel definition: built-in, or a panel of an installed external
 * module (`ext_…` dock ids; active or not — its gate shows the placeholder).
 */
export function getPanel(id: string): PanelDefinition | undefined {
  return BY_ID.get(id) ?? (isExternalDockId(id) ? findExternalPanel(id) : undefined);
}

/** Whether a panel's module is enabled (core panels always are; unknown ids are not). */
export function isPanelAvailable(id: string): boolean {
  const def = getPanel(id);
  if (!def) return false;
  if (def.external) return isExternalActive(useModulesStore.getState().modules.find((m) => m.id === def.external?.moduleId));
  return isModuleEnabled(def.module);
}

/**
 * Panels of enabled modules, in registry order, then the panels of running
 * external modules: what the dock menu, Window Library, palette and layout
 * presets offer. Re-read it when modules change (`useModulesVersion`).
 */
export function availablePanels(): PanelDefinition[] {
  return [...PANELS.filter((p) => isModuleEnabled(p.module)), ...externalPanels()];
}

/** Placement of a panel in a layout preset. */
export interface PresetSlot {
  panel: string;
  /** Group anchor: panel id already placed, with direction; omitted = first panel. */
  position?: { referencePanel: string; direction: "left" | "right" | "above" | "below" | "within" };
}

/** Panel focused when the default layout is applied: the AI Manager is the primary entry point (§1). */
export const DEFAULT_FOCUSED_PANEL = "manager";

/** Default "Coding" layout preset (§29). */
export const CODING_PRESET: readonly PresetSlot[] = [
  { panel: "code" },
  { panel: "manager", position: { referencePanel: "code", direction: "within" } },
  { panel: "files", position: { referencePanel: "code", direction: "left" } },
  { panel: "agents", position: { referencePanel: "code", direction: "right" } },
  { panel: "tasks", position: { referencePanel: "agents", direction: "within" } },
  { panel: "logs", position: { referencePanel: "code", direction: "below" } },
  { panel: "terminal", position: { referencePanel: "logs", direction: "within" } },
  { panel: "git", position: { referencePanel: "logs", direction: "within" } },
];
