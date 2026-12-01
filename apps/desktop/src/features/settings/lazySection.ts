/**
 * Settings section components load on first show, each in its own chunk
 * (the Settings view renders them inside Suspense with the themed panel
 * skeleton). Section metadata (id, title, icon, order, module) stays static
 * in the registry, so navigation, deep links (`openSettings("modules")`),
 * module gating and palette commands work without loading any section code.
 */
import { type ComponentType, lazy } from "react";

import type { SettingsSectionProps } from "./sections";

/** A React.lazy section component over a loader that resolves to the component. */
export function lazySection(load: () => Promise<ComponentType<SettingsSectionProps>>): ComponentType<SettingsSectionProps> {
  return lazy(() => load().then((component) => ({ default: component })));
}
