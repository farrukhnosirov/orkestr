/**
 * Guard for the webview entry (`main.tsx`): every window (main shell, HUD,
 * detached panel) must mount exactly one root. A merge once rendered `<App />`
 * twice, which stacked two shells in the main window (the page scrolled and
 * every panel, store subscription and robot host ran twice) and drew the full
 * shell behind the HUD and detached panels.
 */
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const source = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "main.tsx"), "utf8");
const count = (needle: string) => source.split(needle).length - 1;

describe("webview entry", () => {
  it("mounts exactly one root component per window", () => {
    expect(count("<App />")).toBe(1);
    expect(count("<HudApp />")).toBe(1);
    expect(count("<DetachedPanelApp ")).toBe(1);
    expect(count(".render(")).toBe(1);
  });
});

describe("startup bundle", () => {
  const app = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "App.tsx"), "utf8");
  const staticImport = (text: string, path: string) => new RegExp(`^import [^;]*from "${path.replace(/[./]/g, "\$&")}";`, "m").test(text);

  it("loads the HUD, orb and detached-panel roots only in their own windows", () => {
    for (const path of ["./features/hud/HudApp", "./features/orb/OrbApp", "./features/layout/DetachedPanelApp"]) {
      expect(staticImport(source, path), path).toBe(false);
      expect(source, path).toContain(`import("${path}")`);
    }
  });

  it("loads overlays that are closed at startup on first open", () => {
    for (const path of [
      "./features/onboarding/OnboardingWizard",
      "./features/theme/ThemeEditor",
      "./features/layout/LayoutEditor",
      "./features/layout/LayoutDialogs",
      "./features/workbench/WorkbenchDialogs",
      "./features/windowLibrary/WindowLibrary",
      "./panels/MissionControl",
      "./features/assistant/AssistantSurface",
    ]) {
      expect(staticImport(app, path), path).toBe(false);
      expect(app, path).toContain(`import("${path}")`);
    }
  });
});

describe("translations", () => {
  const resources = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "i18n", "resources.ts"), "utf8");

  it("are loaded per language on demand, not bundled into the startup code", () => {
    expect(resources).not.toMatch(/import\.meta\.glob/);
    expect(resources).toContain('import("./bundles/en")');
    expect(resources).toContain('import("./bundles/ru")');
  });

  it("are in place before the first paint", () => {
    expect(source).toContain("i18nReady.then(start");
    expect(source).not.toMatch(/^createRoot\(/m);
  });
});
