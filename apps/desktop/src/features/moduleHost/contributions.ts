/**
 * Turns an external module's `contributes` into plain definitions the app
 * registries can consume (panels, palette commands, settings sections,
 * status bar items, voice commands, menu items). Titles are getters over the
 * current UI language, like the built-in registries.
 *
 * Ids are namespaced so they can never collide with built-in ones (built-in
 * ids never contain `:`): panel `module:<moduleId>/<panelId>`, command
 * `module:<moduleId>/<commandId>`, settings `module:<moduleId>/<id>`.
 */
import { localized, type ModuleManifest, type ModuleView } from "@orkestr/module-sdk";

import { currentLanguage } from "../../i18n";

/** Prefix of every module contribution id. */
export const MODULE_ID_PREFIX = "module:";

export function contributionId(moduleId: string, id: string): string {
  return `${MODULE_ID_PREFIX}${moduleId}/${id}`;
}

/** Splits a contribution id; null for built-in ids. */
export function parseContributionId(id: string): { moduleId: string; id: string } | null {
  if (!id.startsWith(MODULE_ID_PREFIX)) return null;
  const rest = id.slice(MODULE_ID_PREFIX.length);
  const slash = rest.indexOf("/");
  if (slash <= 0 || slash === rest.length - 1) return null;
  return { moduleId: rest.slice(0, slash), id: rest.slice(slash + 1) };
}

type Lang = () => string;

export interface ModulePanelDef {
  id: string;
  moduleId: string;
  view: ModuleView;
  readonly title: string;
  readonly description: string;
  /** Lucide icon name (the registry maps it, falling back to a generic icon). */
  icon: string | null;
}

export interface ModuleCommandDef {
  id: string;
  moduleId: string;
  commandId: string;
  readonly title: string;
  readonly group: string;
  /** Panel to open (registry id), or null → send `command:<id>` to the backend. */
  openPanel: string | null;
  /** Backend handler name when `openPanel` is null. */
  invoke: string | null;
}

export interface ModuleSettingsDef {
  id: string;
  moduleId: string;
  view: ModuleView;
  readonly title: string;
}

export interface ModuleStatusBarDef {
  id: string;
  moduleId: string;
  readonly text: string;
  readonly tooltip: string | null;
  command: string | null;
  alignment: "left" | "right";
}

export interface ModuleVoiceCommandDef {
  moduleId: string;
  phrases: readonly string[];
  command: string;
}

export interface ModuleMenuDef {
  moduleId: string;
  location: "tools" | "view" | "help" | "panelContext";
  command: string;
}

export function contributionsToPanels(m: ModuleManifest, lang: Lang = currentLanguage): ModulePanelDef[] {
  return m.contributes.panels.map((p) => ({
    id: contributionId(m.id, p.id),
    moduleId: m.id,
    view: { kind: "panel", id: p.id },
    get title() {
      return localized(p.title, lang());
    },
    get description() {
      return m.description || m.name;
    },
    icon: p.icon ?? null,
  }));
}

export function contributionsToCommands(m: ModuleManifest, lang: Lang = currentLanguage): ModuleCommandDef[] {
  return m.contributes.commands.map((c) => ({
    id: contributionId(m.id, c.id),
    moduleId: m.id,
    commandId: c.id,
    get title() {
      return localized(c.title, lang());
    },
    get group() {
      return m.name;
    },
    openPanel: c.panel ? contributionId(m.id, c.panel) : null,
    invoke: c.panel ? null : `command:${c.id}`,
  }));
}

export function contributionsToSettings(m: ModuleManifest, lang: Lang = currentLanguage): ModuleSettingsDef[] {
  return m.contributes.settings.map((s) => ({
    id: contributionId(m.id, s.id),
    moduleId: m.id,
    view: { kind: "settings", id: s.id },
    get title() {
      return localized(s.title, lang());
    },
  }));
}

export function contributionsToStatusBar(m: ModuleManifest, lang: Lang = currentLanguage): ModuleStatusBarDef[] {
  return m.contributes.statusBar.map((s) => ({
    id: contributionId(m.id, s.id),
    moduleId: m.id,
    get text() {
      return localized(s.text, lang());
    },
    get tooltip() {
      return s.tooltip === undefined ? null : localized(s.tooltip, lang());
    },
    command: s.command ? contributionId(m.id, s.command) : null,
    alignment: s.alignment,
  }));
}

export function contributionsToVoiceCommands(m: ModuleManifest): ModuleVoiceCommandDef[] {
  return m.contributes.voiceCommands.map((v) => ({
    moduleId: m.id,
    phrases: [...v.phrases],
    command: contributionId(m.id, v.command),
  }));
}

export function contributionsToMenus(m: ModuleManifest): ModuleMenuDef[] {
  return m.contributes.menus.map((x) => ({ moduleId: m.id, location: x.location, command: contributionId(m.id, x.command) }));
}

/** Everything a module contributes. */
export function moduleContributions(m: ModuleManifest, lang: Lang = currentLanguage) {
  return {
    panels: contributionsToPanels(m, lang),
    commands: contributionsToCommands(m, lang),
    settings: contributionsToSettings(m, lang),
    statusBar: contributionsToStatusBar(m, lang),
    voiceCommands: contributionsToVoiceCommands(m),
    menus: contributionsToMenus(m),
  };
}
