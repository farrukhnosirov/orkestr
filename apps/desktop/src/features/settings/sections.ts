/**
 * Settings section registry. Each feature contributes a section by appending
 * an entry here (one line + one import). The Settings view renders them in order.
 * Components are `lazySection(() => import(...))`: metadata is static, code loads on first show.
 */
import { Blocks, Info, MonitorCog, SlidersHorizontal, type LucideIcon } from "lucide-react";
import type { ComponentType } from "react";

import { t } from "../../i18n";
import { moduleOfSettingsSection } from "../../modules/catalog";
import { isModuleEnabled } from "../../modules/store";
import { externalSettingsSections } from "../moduleHost/registry";
import { editorSettingsSection } from "../extensions";
import { visualSettingsSection } from "../performance/section";
import { managerSettingsSection, providersSettingsSection, sourcesSettingsSection } from "../providers";
import { qualitySettingsSection } from "../quality";
import { updatesSettingsSection } from "../updates";
import { soundSettingsSection, voiceSettingsSection } from "../voice";
import { vscodeSettingsSection } from "../vscode";
import { lazySection } from "./lazySection";

// Section components load on first show (`lazySection`); only metadata is static.
const GeneralSection = lazySection(() => import("./sections/GeneralSection").then((m) => m.GeneralSection));
const ModulesSection = lazySection(() => import("../../modules/ModulesSection").then((m) => m.ModulesSection));
const SystemSection = lazySection(() => import("./sections/SystemSection").then((m) => m.SystemSection));
const AboutSection = lazySection(() => import("./sections/AboutSection").then((m) => m.AboutSection));

export interface SettingsSectionProps {
  /** Active project, or null for global settings. */
  projectId: string | null;
}

export interface SettingsSection {
  /** Stable id (used in deep links, e.g. `settings:providers`). */
  id: string;
  /** Localized title — define it as a getter over `t()` so it follows language switches. */
  readonly title: string;
  icon: LucideIcon;
  /** Lower comes first. */
  order: number;
  component: ComponentType<SettingsSectionProps>;
}

export const settingsSections: SettingsSection[] = [
  {
    id: "general",
    get title() {
      return t("shell:settings.sectionTitles.general");
    },
    icon: SlidersHorizontal,
    order: 0,
    component: GeneralSection,
  },
  {
    // Orkestr 2.0: built-in and external modules on / off.
    id: "modules",
    get title() {
      return t("modules:section.title");
    },
    icon: Blocks,
    order: 880,
    component: ModulesSection,
  },
  {
    id: "system",
    get title() {
      return t("shell:settings.sectionTitles.system");
    },
    icon: MonitorCog,
    order: 900,
    component: SystemSection,
  },
  {
    id: "about",
    get title() {
      return t("shell:settings.sectionTitles.about");
    },
    icon: Info,
    order: 1000,
    component: AboutSection,
  },
];
settingsSections.push(providersSettingsSection, managerSettingsSection, sourcesSettingsSection);
settingsSections.push(qualitySettingsSection);
// Phase 3: Interface (Performance Mode, density, HUD, UI change history).
settingsSections.push(visualSettingsSection);
// voice-sound (Phase 3)
settingsSections.push(voiceSettingsSection, soundSettingsSection);
// Embedded VS Code
settingsSections.push(vscodeSettingsSection);
// VS Code extensions: editor theme, icon theme, language servers (ADR-0025)
settingsSections.push(editorSettingsSection);
// App updates + data backups (ADR-0048)
settingsSections.push(updatesSettingsSection);

/** Whether a section's module is enabled (`modules/catalog.ts`; core sections always are). */
export function isSectionAvailable(section: Pick<SettingsSection, "id">): boolean {
  return isModuleEnabled(moduleOfSettingsSection(section.id));
}

/**
 * Sections of enabled modules in display order (what the Settings view
 * shows). Without a list: the registry plus the sections of running external
 * modules (their pages in the module's sandboxed iframe).
 */
export function visibleSections(list?: readonly SettingsSection[]): SettingsSection[] {
  if (list) return orderedSections(list).filter(isSectionAvailable);
  return orderedSections([...settingsSections.filter(isSectionAvailable), ...externalSettingsSections()]);
}

/** Sections in display order (stable for equal `order`). */
export function orderedSections(list: readonly SettingsSection[] = settingsSections): SettingsSection[] {
  return list
    .map((s, i) => ({ s, i }))
    .sort((a, b) => a.s.order - b.s.order || a.i - b.i)
    .map((x) => x.s);
}
