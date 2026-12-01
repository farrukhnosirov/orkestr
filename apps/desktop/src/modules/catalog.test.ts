// Guards of the module catalogue (Orkestr 2.0): every UI → module mapping
// points at real UI elements and real modules, built-in module names are
// translated, and panels load lazily (no panel code in the startup bundle).
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { i18n } from "../i18n";
import { PANELS } from "../panels/registry";
import {
  AREA_MODULES,
  BUILTIN_MODULE_IDS,
  FEATURE_MODULES,
  isBuiltinModuleId,
  moduleOfCommand,
  moduleOfMethod,
  moduleOfPanel,
  moduleOfSettingsSection,
  modulesOfMethods,
  PANEL_MODULES,
  SETTINGS_SECTION_MODULES,
} from "./catalog";

const LAZY = Symbol.for("react.lazy");

describe("module catalogue", () => {
  it("maps only registered panels, and every panel carries its module from the catalogue", () => {
    const ids = new Set(PANELS.map((p) => p.id));
    for (const id of Object.keys(PANEL_MODULES)) expect(ids.has(id), id).toBe(true);
    for (const p of PANELS) expect(p.module, p.id).toBe(moduleOfPanel(p.id));
    // core panels stay unlabelled
    for (const id of ["manager", "code", "files", "terminal", "git", "agents", "tasks", "logs", "costs", "missionControl"]) {
      expect(PANELS.find((p) => p.id === id)?.module, id).toBeUndefined();
    }
  });

  it("points every mapping at a known built-in module", () => {
    const all = [
      ...Object.values(PANEL_MODULES),
      ...Object.values(FEATURE_MODULES),
      ...Object.values(AREA_MODULES),
      ...Object.values(SETTINGS_SECTION_MODULES).flatMap((r) => (typeof r === "string" ? [r] : [...r])),
    ];
    for (const id of all) expect(isBuiltinModuleId(id), id).toBe(true);
  });

  it("has a name and a description for every built-in module in en and ru", () => {
    for (const lng of ["en", "ru"]) {
      for (const id of BUILTIN_MODULE_IDS) {
        expect(i18n.exists(`modules:builtin.${id}.name`, { lng }), `${lng}:${id}.name`).toBe(true);
        expect(i18n.exists(`modules:builtin.${id}.description`, { lng }), `${lng}:${id}.description`).toBe(true);
      }
    }
  });

  it("resolves commands, settings sections and RPC methods to their module", () => {
    expect(moduleOfCommand("codex.open")).toBe("codex");
    expect(moduleOfCommand("panel.open.codex")).toBe("codex");
    expect(moduleOfCommand("panel.open.code")).toBeUndefined();
    expect(moduleOfCommand("orkestr.askClaude")).toBe("claudeCode");
    expect(moduleOfCommand("hud.toggle")).toBeUndefined();
    expect(moduleOfCommand("hud.collapse")).toBeUndefined();
    expect(moduleOfCommand("cursor.start")).toBe("computer");
    expect(moduleOfCommand("extensions.open")).toBe("editorExtensions");
    expect(moduleOfCommand("performance.mode.eco")).toBeUndefined();
    expect(moduleOfCommand("project.create")).toBeUndefined();
    expect(moduleOfSettingsSection("voice")).toBe("voice");
    expect(moduleOfSettingsSection("remoteSync")).toEqual(["remote", "sync"]);
    expect(moduleOfSettingsSection("general")).toBeUndefined();
    expect(moduleOfMethod("engines.status")).toBe("codex");
    expect(moduleOfMethod("computer.cursorStart")).toBe("computer");
    expect(moduleOfMethod("nodes.enroll")).toBe("cluster");
    expect(moduleOfMethod("nodes.list")).toBeUndefined();
    // Mission Control's snapshot is core; only the Dashboards panel's area is optional.
    expect(moduleOfMethod("dashboard.snapshot")).toBeUndefined();
    expect(moduleOfMethod("dashboards.list")).toBe("dashboards");
    expect(modulesOfMethods(["vscode.status", "agents.list", "lsp.start", "vscode.execute"])).toEqual(["vscode", "editorExtensions"]);
  });
});

describe("lazy panels", () => {
  it("registers every panel as a React.lazy component with a loader", () => {
    for (const p of PANELS) {
      expect((p.component as unknown as { $$typeof: symbol }).$$typeof, p.id).toBe(LAZY);
      expect(typeof p.load, p.id).toBe("function");
    }
  });

  it("keeps panel code out of the registry module (dynamic imports only)", () => {
    // vitest runs from apps/desktop (jsdom: `import.meta.url` is not a file URL).
    const source = readFileSync(join(process.cwd(), "src/panels/registry.ts"), "utf8");
    // `import X from "./Agents"` would pull the panel into the startup chunk.
    expect(source).not.toMatch(/^import\s+\w+\s+from\s+"\.\/[A-Z]/m);
    expect(source.match(/\(\) => import\("\.\/[A-Z]\w+"\)/g)?.length).toBe(PANELS.length);
  });

  it("loads a panel module on demand", async () => {
    const browser = PANELS.find((p) => p.id === "browser");
    const mod = await browser?.load();
    expect(typeof mod?.default).toBe("function");
  });
});
