import "@orkestr/ui/styles.css";
import "dockview-react/dist/styles/dockview.css";
import "./styles/app.css";

import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { RootBoundary } from "./components/CrashFallback";
import { ContextMenuProvider, setContextMenuEnvironment } from "./features/contextMenu";
import { askManager } from "./features/files/actions";
import { SEARCH_PREFIX, usePaletteStore } from "./features/search/paletteStore";
import { parseDetachedRoute } from "./features/layout/route";
import { isHudWindow } from "./features/hud/hudWindow";
import { isOrbWindow } from "./features/orb/shell";
import { i18nReady } from "./i18n";
import { installLanguageEffects } from "./lib/language";
import { installWidgetDocumentLoader } from "./lib/tauri";
import { ownActiveProject, useAppStore } from "./store/app";

// The HUD, orb and detached-panel roots load only in their own windows (own
// chunks); the main window does not parse them.
const DetachedPanelApp = lazy(() => import("./features/layout/DetachedPanelApp").then((m) => ({ default: m.DetachedPanelApp })));
const HudApp = lazy(() => import("./features/hud/HudApp").then((m) => ({ default: m.HudApp })));
const OrbApp = lazy(() => import("./features/orb/OrbApp").then((m) => ({ default: m.OrbApp })));

/** Mounts this window's root (after the UI language is loaded: no raw keys on the first paint). */
function start(): void {
  installLanguageEffects();
  const root = document.getElementById("root");
  if (!root) throw new Error("#root element missing");

  // Detached panel windows load the same bundle at `#/panel/<id>` (layout-multimonitor, Phase 3).
  const detached = parseDetachedRoute(window.location.hash);
  const hud = !detached && isHudWindow();
  // The floating orb (ADR-0045): transparent from the first paint.
  const orb = !detached && !hud && isOrbWindow();
  if (orb) document.documentElement.dataset["okWindow"] = "orb";
  // Only the main shell persists the active project; the other windows follow it.
  if (!detached && !hud && !orb) ownActiveProject();
  // Plugin widgets (dashboards) render in the main shell and detached panels.
  if (!hud && !orb) installWidgetDocumentLoader();
  // Orkestr's own context menu: window-specific default actions on selected text.
  // The HUD and the orb get the menu without the shell actions (copy / paste only).
  if (!hud && !orb) {
    setContextMenuEnvironment({
      askManager: (text) => askManager({ text, projectId: useAppStore.getState().activeProjectId }),
      // Global search lives in the main window's command palette.
      ...(detached ? {} : { searchInOrkestr: (text: string) => usePaletteStore.getState().openPalette(`${SEARCH_PREFIX}${text}`) }),
    });
  }

  createRoot(root).render(
    <StrictMode>
      <RootBoundary>
        <ContextMenuProvider>
          {/* Exactly one root per window: detached panel, HUD, orb, or the main shell. */}
          {detached || hud || orb ? (
            <Suspense fallback={null}>{detached ? <DetachedPanelApp route={detached} /> : hud ? <HudApp /> : <OrbApp />}</Suspense>
          ) : (
            <App />
          )}
        </ContextMenuProvider>
      </RootBoundary>
    </StrictMode>,
  );
}

void i18nReady.then(start, (e: unknown) => {
  // A failed language download must not leave a blank window: render with keys.
  console.error("failed to load the UI language", e);
  start();
});
