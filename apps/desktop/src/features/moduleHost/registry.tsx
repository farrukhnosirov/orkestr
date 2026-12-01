/**
 * External module contributions in the app registries (Orkestr 2.0, stage 4).
 *
 * Only modules that are enabled **and** running contribute
 * (`modules/external.ts` → `isExternalActive`): their panels join the dock,
 * the Window Library and the palette; their commands join the palette and
 * voice; their settings sections, status bar items and menu items appear.
 * When a module is disabled or stops, all of it disappears; a panel that
 * stays open in the layout shows the module placeholder (`ModuleGate`).
 *
 * Definitions are cached per module version so lazy components and getters
 * keep their identity across renders. Module pages load on demand
 * (`ExternalViews.tsx`).
 */
import type { ModuleManifest } from "@orkestr/module-sdk";
import { localized } from "@orkestr/module-sdk";
import { Settings2 } from "lucide-react";
import { type ComponentType, lazy, Suspense } from "react";

import { workspaceActions } from "../../components/workspaceActions";
import { currentLanguage, t } from "../../i18n";
import { describeError } from "../../i18n/errors";
import { activeExternalManifests, type ExternalSnapshot, externalModules, manifestOf } from "../../modules/external";
import { modulesApi } from "../../modules/externalApi";
import { moduleName } from "../../modules/names";
import { useModulesStore, type ModulesState } from "../../modules/store";
import { PanelSkeleton } from "../../modules/ModuleGate";
import type { PanelDefinition, PanelProps } from "../../panels/types";
import { useNotificationsStore } from "../notifications/notificationsStore";
import type { AppCommand } from "../commands/registry";
import type { SettingsSection, SettingsSectionProps } from "../settings/sections";
import {
  contributionsToCommands,
  contributionsToMenus,
  contributionsToPanels,
  contributionsToSettings,
  contributionsToStatusBar,
  contributionsToVoiceCommands,
  type ModuleCommandDef,
  type ModuleMenuDef,
  type ModuleStatusBarDef,
  type ModuleVoiceCommandDef,
  parseContributionId,
} from "./contributions";
import { MODULE_FALLBACK_ICON, moduleIcon } from "./icons";

type Snapshot = ExternalSnapshot;

/** dockview component shared by every external module panel (params carry the panel id). */
export const EXTERNAL_PANEL_COMPONENT = "moduleHost";

/** Prefix of external panels' dock ids (built-in panel ids never use it). */
export const EXTERNAL_DOCK_PREFIX = "ext_";

/** Settings sections of modules sit just before Settings → Modules (880). */
const SETTINGS_ORDER = 870;

/** Same rule as the layout schema / core (`is_valid_panel_id`). */
const DOCK_ID = /^[a-zA-Z][a-zA-Z0-9_-]{0,47}$/;

function fnv1a(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(36);
}

/**
 * Dock id of an external panel. Layout documents only accept short
 * `[a-zA-Z0-9_-]` ids, so `acme.hello` / `main` becomes `ext_acme_hello__main`
 * (module ids have no `_`, panel ids neither) — or a hash when that is too long.
 */
export function dockPanelId(moduleId: string, panelId: string): string {
  const readable = `${EXTERNAL_DOCK_PREFIX}${moduleId.replace(/\./g, "_")}__${panelId}`;
  return DOCK_ID.test(readable) ? readable : `${EXTERNAL_DOCK_PREFIX}${fnv1a(`${moduleId}/${panelId}`)}`;
}

/** Whether a dock id belongs to an external module panel. */
export function isExternalDockId(id: string): boolean {
  return id.startsWith(EXTERNAL_DOCK_PREFIX);
}

/** Module id of a readable external dock id (null for hashed ids). */
export function moduleIdOfDockId(id: string): string | null {
  if (!isExternalDockId(id)) return null;
  const rest = id.slice(EXTERNAL_DOCK_PREFIX.length);
  const sep = rest.indexOf("__");
  return sep > 0 ? rest.slice(0, sep).replace(/_/g, ".") : null;
}

// ── lazy views ───────────────────────────────────────────────────────────────

const LazyPanelView = lazy(() => import("./ExternalViews").then((m) => ({ default: m.ExternalPanelView })));
const LazySettingsView = lazy(() => import("./ExternalViews").then((m) => ({ default: m.ExternalSettingsView })));

// ── per-module cache ─────────────────────────────────────────────────────────

interface ModuleDefs {
  panels: PanelDefinition[];
  commands: AppCommand[];
  settings: SettingsSection[];
  statusBar: ModuleStatusBarDef[];
  voice: ModuleVoiceCommandDef[];
  menus: ModuleMenuDef[];
}

const cache = new Map<string, { manifest: ModuleManifest; defs: ModuleDefs }>();

function allLanguages(text: Parameters<typeof localized>[0]): string[] {
  const list = typeof text === "string" ? [text] : Object.values(text);
  return [...new Set(list.filter(Boolean))];
}

function buildPanel(m: ModuleManifest, p: ReturnType<typeof contributionsToPanels>[number]): PanelDefinition {
  const id = dockPanelId(m.id, p.view.id);
  const source = m.contributes.panels.find((x) => x.id === p.view.id);
  const titles = source ? allLanguages(source.title) : [p.title];
  const Body: ComponentType<PanelProps> = () => <LazyPanelView moduleId={m.id} viewId={p.view.id} />;
  Body.displayName = `ModulePanel(${m.id}/${p.view.id})`;
  const load = () => Promise.resolve({ default: Body });
  return {
    id,
    icon: moduleIcon(p.icon),
    phase: 0,
    category: "ecosystem",
    component: lazy(load),
    load,
    external: { moduleId: m.id, viewId: p.view.id, titles },
    get title() {
      return p.title;
    },
    get description() {
      return m.description || m.name;
    },
    get summary() {
      return m.description || t("moduleHost:panel.summary", { module: m.name });
    },
    get details() {
      return t("moduleHost:panel.details", { module: m.name, publisher: m.publisher, version: m.version, description: m.description || m.name });
    },
    get tags() {
      return [m.name, m.publisher, m.id, ...titles];
    },
  };
}

function buildCommand(m: ModuleManifest, c: ModuleCommandDef): AppCommand {
  return {
    id: c.id,
    get title() {
      return c.title;
    },
    get group() {
      return c.group;
    },
    icon: c.openPanel ? moduleIcon(m.contributes.panels.find((p) => contributionPanelId(m.id, p.id) === c.openPanel)?.icon) : MODULE_FALLBACK_ICON,
    keywords: [m.name, m.id, m.publisher, ...allLanguages(m.contributes.commands.find((x) => x.id === c.commandId)?.title ?? ""), "module", "модуль"],
    run: () => runModuleCommandDef(c),
  };
}

function contributionPanelId(moduleId: string, panelId: string): string {
  return `module:${moduleId}/${panelId}`;
}

function buildSettings(m: ModuleManifest, s: ReturnType<typeof contributionsToSettings>[number]): SettingsSection {
  const Body: ComponentType<SettingsSectionProps> = () => (
    <Suspense fallback={<PanelSkeleton title={s.title} />}>
      <LazySettingsView moduleId={m.id} viewId={s.view.id} />
    </Suspense>
  );
  Body.displayName = `ModuleSettings(${m.id}/${s.view.id})`;
  return {
    id: s.id,
    get title() {
      return s.title;
    },
    icon: Settings2,
    order: SETTINGS_ORDER,
    component: Body,
  };
}

function defsOf(m: ModuleManifest): ModuleDefs {
  const key = `${m.id}@${m.version}`;
  const hit = cache.get(key);
  if (hit && hit.manifest === m) return hit.defs;
  // Same version, new object (a fresh list): keep the old definitions when the contributions are equal.
  if (hit && JSON.stringify(hit.manifest.contributes) === JSON.stringify(m.contributes) && hit.manifest.name === m.name) return hit.defs;
  const lang = currentLanguage;
  const defs: ModuleDefs = {
    panels: contributionsToPanels(m, lang).map((p) => buildPanel(m, p)),
    commands: contributionsToCommands(m, lang).map((c) => buildCommand(m, c)),
    settings: contributionsToSettings(m, lang).map((s) => buildSettings(m, s)),
    statusBar: contributionsToStatusBar(m, lang),
    voice: contributionsToVoiceCommands(m),
    menus: contributionsToMenus(m),
  };
  cache.set(key, { manifest: m, defs });
  return defs;
}

// ── queries (active modules only) ────────────────────────────────────────────

function activeDefs(s: Snapshot): ModuleDefs[] {
  return activeExternalManifests(s).map(defsOf);
}

/** Panels of active external modules (dock menu, palette, Window Library). */
export function externalPanels(s: Snapshot = useModulesStore.getState()): PanelDefinition[] {
  return activeDefs(s).flatMap((d) => d.panels);
}

/**
 * Panel definition for a dock id — of any installed module, active or not
 * (an open panel of a disabled module renders its placeholder).
 */
export function findExternalPanel(dockId: string, s: Pick<ModulesState, "modules" | "installed"> = useModulesStore.getState()): PanelDefinition | undefined {
  if (!isExternalDockId(dockId)) return undefined;
  for (const info of externalModules(s)) {
    const m = manifestOf(info, s);
    if (!m) continue;
    const def = defsOf(m).panels.find((p) => p.id === dockId);
    if (def) return def;
  }
  return undefined;
}

/** Palette commands of active external modules. */
export function externalCommands(s: Snapshot = useModulesStore.getState()): AppCommand[] {
  return activeDefs(s).flatMap((d) => d.commands);
}

/** Settings sections of active external modules. */
export function externalSettingsSections(s: Snapshot = useModulesStore.getState()): SettingsSection[] {
  return activeDefs(s).flatMap((d) => d.settings);
}

/** Status bar items of active external modules. */
export function externalStatusBarItems(s: Snapshot = useModulesStore.getState()): ModuleStatusBarDef[] {
  return activeDefs(s).flatMap((d) => d.statusBar);
}

/** Voice commands of active external modules. */
export function externalVoiceCommands(s: Snapshot = useModulesStore.getState()): ModuleVoiceCommandDef[] {
  return activeDefs(s).flatMap((d) => d.voice);
}

/** A menu item with its command's title. */
export interface ExternalMenuItem extends ModuleMenuDef {
  readonly title: string;
  readonly moduleName: string;
}

/** Menu items of active external modules (with a known command). */
export function externalMenuItems(s: Snapshot = useModulesStore.getState()): ExternalMenuItem[] {
  return activeDefs(s).flatMap((d) =>
    d.menus.flatMap((menu): ExternalMenuItem[] => {
      const cmd = d.commands.find((c) => c.id === menu.command);
      if (!cmd) return [];
      return [
        {
          ...menu,
          get title() {
            return cmd.title;
          },
          get moduleName() {
            return cmd.group;
          },
        },
      ];
    }),
  );
}

// ── running commands ─────────────────────────────────────────────────────────

function reportFailure(moduleId: string, e: unknown): void {
  useNotificationsStore
    .getState()
    .notify("Error", t("moduleHost:command.failed", { module: moduleName(moduleId) }), describeError(e));
}

async function runModuleCommandDef(c: ModuleCommandDef): Promise<void> {
  if (c.openPanel) {
    const ref = parseContributionId(c.openPanel);
    if (ref) workspaceActions.openPanel(dockPanelId(ref.moduleId, ref.id));
    return;
  }
  if (!c.invoke) return;
  try {
    await modulesApi.invoke(c.moduleId, c.invoke, {});
  } catch (e) {
    reportFailure(c.moduleId, e);
    throw e;
  }
}

/**
 * Runs a module command by contribution id (`module:<id>/<command>`): opens
 * its panel or calls the backend (`modules.invoke` with `command:<id>`).
 * Returns false when no active module has that command.
 */
export async function runExternalCommand(contributionId: string, s: Snapshot = useModulesStore.getState()): Promise<boolean> {
  const cmd = externalCommands(s).find((c) => c.id === contributionId);
  if (!cmd) return false;
  await cmd.run({ projectId: null });
  return true;
}

/** Test helper: forget cached definitions. */
export function resetExternalRegistryForTests(): void {
  cache.clear();
}
