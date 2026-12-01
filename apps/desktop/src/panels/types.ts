import type { LucideIcon } from "lucide-react";
import type { ComponentType, LazyExoticComponent } from "react";

import type { BuiltinModuleId } from "../modules/catalog";

/** Props every panel receives (contract §8). */
export interface PanelProps {
  /** Active project, or null when no project is open. */
  projectId: string | null;
}

export type PanelComponent = ComponentType<PanelProps>;

/** Dynamic import of a panel module (default export = the panel). */
export type PanelLoader = () => Promise<{ default: PanelComponent }>;

/** Icon component (lucide). */
export type PanelIcon = LucideIcon;

/**
 * Window Library category of a panel (Wave 8). Order here is the order of
 * the category rail in the library.
 */
export const PANEL_CATEGORIES = ["work", "ai", "code", "quality", "ops", "monitoring", "ecosystem", "system"] as const;
export type PanelCategory = (typeof PANEL_CATEGORIES)[number];

/** Registry entry of a dockable panel (§14). */
export interface PanelDefinition {
  /** Stable id, also the dockview component name. */
  id: string;
  /** Tab title (localized: registries define it as a getter over `t()`). */
  readonly title: string;
  /** One-line purpose (localized getter). */
  readonly description: string;
  /** Icon. */
  icon: PanelIcon;
  /** Window Library category. */
  category: PanelCategory;
  /** Window Library card text: 1–2 lines (localized getter, `windowLibrary:panels.<id>.summary`). */
  readonly summary: string;
  /** Window Library detail-pane text (localized getter). */
  readonly details: string;
  /** Localized search tags (getter; English and Russian are both searched by the library). */
  readonly tags: readonly string[];
  /** Roadmap phase (§61) in which the panel becomes functional; 0 = available now. */
  phase: number;
  /**
   * The component, lazily loaded (`React.lazy`): render it inside
   * `<Suspense>` (see `modules/ModuleGate.tsx`).
   */
  component: LazyExoticComponent<PanelComponent>;
  /** Loads the panel code (preload before first render, tests). */
  load: PanelLoader;
  /** Optional module owning the panel (`modules/catalog.ts`); absent = core. */
  module?: BuiltinModuleId;
  /**
   * Panel contributed by an external module (Orkestr 2.0): rendered in the
   * module's sandboxed iframe behind its gate (`modules/ModuleGate.tsx`),
   * docked under the shared component `EXTERNAL_PANEL_COMPONENT`.
   */
  external?: ExternalPanelRef;
}

/** Where an external module's panel comes from. */
export interface ExternalPanelRef {
  /** External module id (`publisher.name`). */
  moduleId: string;
  /** Panel id in the module's manifest. */
  viewId: string;
  /** Title in every language the manifest gives (Window Library search). */
  readonly titles: readonly string[];
}
