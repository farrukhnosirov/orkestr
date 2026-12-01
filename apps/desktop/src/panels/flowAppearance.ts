/**
 * Appearance of the React Flow canvases (Tasks graph, Architecture map): the
 * color mode follows the active theme (`data-ok-mode` set by the theme
 * engine) instead of a hard-coded dark, and animated edges are turned off
 * under `prefers-reduced-motion`, in Performance / Battery Saver mode and
 * when the theme disables animations (same policy as the layout UI).
 */
import { useEffect, useState } from "react";

import { useCalmMotion } from "../features/layout/motion";

export type FlowColorMode = "light" | "dark";

function modeFromDom(): FlowColorMode {
  if (typeof document === "undefined") return "dark";
  return document.documentElement.dataset["okMode"] === "light" ? "light" : "dark";
}

export function useFlowAppearance(): { colorMode: FlowColorMode; animate: boolean } {
  const calm = useCalmMotion();
  const [colorMode, setColorMode] = useState<FlowColorMode>(modeFromDom);
  useEffect(() => {
    if (typeof MutationObserver === "undefined") return undefined;
    const obs = new MutationObserver(() => setColorMode(modeFromDom()));
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-ok-mode"] });
    return () => obs.disconnect();
  }, []);
  return { colorMode, animate: !calm };
}
