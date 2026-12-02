// Orkestr 2.0 modules in the desktop UI: the module store (`modules.list`,
// `ModulesChanged`, `modules.setEnabled`, older cores), hiding of disabled
// modules' panels / commands / settings / widgets / alerts, the module gate
// with lazy panels, `module_disabled` errors and Settings → Modules.
import { OrkestrError, type OrkestrClient } from "@orkestr/client";
import type { Event, ModuleInfo } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { lazy } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { availableCommands } from "../features/commands/registry";
import { Toasts } from "../features/notifications/NotificationCenter";
import { notificationFromEvent } from "../features/notifications/fromEvent";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { visibleSections } from "../features/settings/sections";
import { Hud } from "../features/hud/Hud";
import { registerHudVoiceSlot } from "../features/hud/hudData";
import { executeIntent, type VoiceDeps } from "../features/voice/pipeline/executor";
import { libraryEntries } from "../features/windowLibrary/catalog";
import { applyLanguagePreference } from "../i18n";
import { describeError } from "../i18n/errors";
import { shellControls } from "../lib/tauri";
import { useAppStore } from "../store/app";
import { getWidget, isWidgetAvailable } from "../panels/MissionControl/widgets/registry";
import { availablePanels, isPanelAvailable, PANELS } from "../panels/registry";
import type { PanelDefinition } from "../panels/types";
import { reportModuleDisabled, resetModuleReportsForTests } from "./actions";
import { PanelBody } from "./ModuleGate";
import { enabledDependents, ModulesSection } from "./ModulesSection";
import {
  isModuleEnabled,
  loadModules,
  resetModulesForTests,
  setModulesClientForTests,
  startModulesSync,
  useModulesStore,
} from "./store";

// ── fixtures ─────────────────────────────────────────────────────────────────

function mod(id: string, enabled: boolean, over: Partial<ModuleInfo> = {}): ModuleInfo {
  return {
    id,
    kind: "builtin",
    enabled,
    state: enabled ? "running" : "disabled",
    requires: [],
    requiredBy: [],
    areas: [id],
    version: "2.0.0",
    name: null,
    description: null,
    error: null,
    ...over,
  };
}

const CORE = mod("core", true, { kind: "core" });

type Call = [string, unknown];

/** Fake client: answers `call` from a handler, records calls, delivers events. */
function fakeClient(handler: (method: string, params: unknown) => unknown) {
  const calls: Call[] = [];
  let onEvent: ((ev: Event) => void) | null = null;
  const client = {
    call: vi.fn(async (method: string, params: unknown) => {
      calls.push([method, params]);
      const r = handler(method, params);
      if (r instanceof Error) throw r;
      return r;
    }),
    onStateChange: (listener: (state: string) => void) => {
      listener("open");
      return () => undefined;
    },
    subscribe: (_topics: string[], h: (ev: Event) => void) => {
      onEvent = h;
      return () => {
        onEvent = null;
      };
    },
  };
  return {
    client: client as unknown as OrkestrClient,
    calls,
    emit: (ev: Partial<Event>) => onEvent?.(ev as Event),
  };
}

function setModules(modules: ModuleInfo[]): void {
  act(() => useModulesStore.getState().apply(modules));
}

const flush = () => act(async () => {
  await new Promise((r) => setTimeout(r, 0));
});

beforeEach(async () => {
  resetModulesForTests();
  resetModuleReportsForTests();
  useNotificationsStore.setState({ items: [], toasts: [], doNotDisturb: false });
  await applyLanguagePreference("en");
});

afterEach(() => {
  cleanup();
  resetModulesForTests();
});

// ── store ────────────────────────────────────────────────────────────────────

describe("module store", () => {
  it("treats everything as enabled until the list is known", () => {
    expect(useModulesStore.getState().status).toBe("idle");
    expect(isModuleEnabled("computer")).toBe(true);
    expect(isModuleEnabled(undefined)).toBe(true);
  });

  it("loads modules.list on connect and follows ModulesChanged", async () => {
    const f = fakeClient(() => ({ modules: [CORE, mod("voice", false), mod("codex", true)] }));
    startModulesSync(f.client);
    await flush();
    expect(f.calls[0]).toEqual(["modules.list", {}]);
    expect(useModulesStore.getState().status).toBe("ready");
    expect(isModuleEnabled("voice")).toBe(false);
    expect(isModuleEnabled("codex")).toBe(true);
    // a module the core does not list (newer UI) counts as enabled
    expect(isModuleEnabled("benchmarks")).toBe(true);
    // "any of" requirement
    expect(isModuleEnabled(["voice", "codex"])).toBe(true);
    act(() => f.emit({ kind: "ModulesChanged", payload: { modules: [CORE, mod("voice", true), mod("codex", false)] } } as Partial<Event>));
    expect(isModuleEnabled("voice")).toBe(true);
    expect(isModuleEnabled("codex")).toBe(false);
  });

  it("an older core without modules.* → all modules enabled", async () => {
    const f = fakeClient(() => new OrkestrError("bad_request", "unknown method `modules.list`"));
    await loadModules(f.client);
    expect(useModulesStore.getState().status).toBe("unsupported");
    expect(isModuleEnabled("computer")).toBe(true);
  });

  it("setEnabled sends the call and applies the answer (restart flag sticks)", async () => {
    const f = fakeClient(() => ({ modules: [CORE, mod("voice", true, { state: "restartRequired" })], restartRequired: true }));
    setModulesClientForTests(f.client);
    setModules([CORE, mod("voice", false)]);
    const { setModuleEnabled } = await import("./store");
    await act(async () => {
      await setModuleEnabled("voice", true);
    });
    expect(f.calls).toEqual([["modules.setEnabled", { id: "voice", enabled: true, cascade: false }]]);
    expect(isModuleEnabled("voice")).toBe(true);
    expect(useModulesStore.getState().restartRequired).toBe(true);
  });
});

// ── hiding ───────────────────────────────────────────────────────────────────

describe("disabled modules are hidden", () => {
  beforeEach(() => setModules([CORE, mod("codex", false), mod("voice", false), mod("cluster", false), mod("deploy", false), mod("monitor", true)]));

  it("from the panel lists (dock menu, palette, Window Library, presets)", () => {
    const ids = availablePanels().map((p) => p.id);
    expect(ids).not.toContain("codex");
    expect(ids).not.toContain("nodes");
    expect(ids).not.toContain("deployments");
    expect(ids).toContain("monitoring");
    expect(ids).toContain("code");
    expect(isPanelAvailable("codex")).toBe(false);
    expect(isPanelAvailable("manager")).toBe(true);
    expect(libraryEntries().map((e) => e.id)).not.toContain("codex");
  });

  it("from commands and shortcuts", () => {
    const ids = availableCommands().map((c) => c.id);
    expect(ids).not.toContain("codex.open");
    expect(ids).not.toContain("voice.open");
    expect(ids).not.toContain("voice.toggleSounds");
    // The HUD is core: it stays without voice (only its voice slot goes).
    expect(ids).toContain("hud.toggle");
    expect(ids).toContain("hud.collapse");
    expect(ids).toContain("claudeCode.open");
    expect(ids).toContain("project.create");
  });

  it("from settings, Mission Control widgets and event alerts", () => {
    const sections = visibleSections().map((s) => s.id);
    expect(sections).not.toContain("voice");
    expect(sections).not.toContain("sound");
    expect(sections).toContain("modules");
    expect(sections).toContain("general");
    const deployments = getWidget("deployments");
    expect(deployments && isWidgetAvailable(deployments)).toBe(false);
    const agents = getWidget("agents");
    expect(agents && isWidgetAvailable(agents)).toBe(true);
    const offline = { kind: "NodeOffline", id: "e1", ts: "2026-12-01T00:00:00Z", projectId: null, payload: { nodeId: "n1", lastSeen: null } } as unknown as Event;
    expect(notificationFromEvent(offline)).toBeNull();
  });

  it("keeps Mission Control's overview with the dashboards module off (dashboard.* is core)", () => {
    setModules([CORE, mod("dashboards", false)]);
    for (const id of ["overview", "projects", "providers"]) {
      const w = getWidget(id);
      expect(w && isWidgetAvailable(w), id).toBe(true);
    }
    expect(isPanelAvailable("dashboards")).toBe(false);
    expect(isPanelAvailable("missionControl")).toBe(true);
  });

  it("keeps the HUD without voice but hides its voice slot", () => {
    registerHudVoiceSlot(() => <span data-testid="hud-voice-slot" />);
    try {
      setModules([CORE, mod("voice", true)]);
      const { unmount } = render(<Hud />);
      expect(screen.getByTestId("hud-voice-slot")).toBeTruthy();
      unmount();
      setModules([CORE, mod("voice", false)]);
      render(<Hud />);
      expect(screen.getByRole("region")).toBeTruthy();
      expect(screen.queryByTestId("hud-voice-slot")).toBeNull();
    } finally {
      registerHudVoiceSlot(null);
    }
  });

  it("from voice: opening a disabled module's panel answers instead of opening", async () => {
    setModules([CORE, mod("monitor", false)]);
    const openPanel = vi.fn();
    const r = await executeIntent({ kind: "openPanel", panel: "monitoring" }, { openPanel } as unknown as VoiceDeps);
    expect(openPanel).not.toHaveBeenCalled();
    expect(r.outcome).toBe("failed");
    expect(r.reply).toBe("Module “Monitoring” is disabled");
  });
});

// ── module gate + lazy panels ────────────────────────────────────────────────

function fakePanel(module: PanelDefinition["module"], loaded: () => void): PanelDefinition {
  const load = async () => {
    loaded();
    return { default: () => <div>panel body</div> };
  };
  const base = PANELS[0] as PanelDefinition;
  return { ...base, id: "probe", title: "Probe", component: lazy(load), load, ...(module ? { module } : {}) } as PanelDefinition;
}

describe("module gate", () => {
  it("waits on the skeleton until the module state is known, without loading the panel", () => {
    const loaded = vi.fn();
    render(<PanelBody def={fakePanel("codex", loaded)} projectId={null} />);
    expect(screen.getByTestId("panel-skeleton")).toBeTruthy();
    expect(loaded).not.toHaveBeenCalled();
  });

  it("replaces a disabled module's panel with a placeholder that enables it", async () => {
    const f = fakeClient(() => ({ modules: [CORE, mod("codex", true)], restartRequired: false }));
    setModulesClientForTests(f.client);
    setModules([CORE, mod("codex", false)]);
    const loaded = vi.fn();
    render(<PanelBody def={fakePanel("codex", loaded)} projectId={null} />);
    expect(screen.getByText("Module “Codex” is disabled")).toBeTruthy();
    expect(loaded).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Enable" }));
    await screen.findByText("panel body");
    expect(f.calls).toEqual([["modules.setEnabled", { id: "codex", enabled: true, cascade: false }]]);
    expect(loaded).toHaveBeenCalledTimes(1);
  });

  it("loads an enabled (or core) panel lazily behind the skeleton", async () => {
    const loaded = vi.fn();
    render(<PanelBody def={fakePanel(undefined, loaded)} projectId={null} />);
    await screen.findByText("panel body");
    expect(loaded).toHaveBeenCalledTimes(1);
  });
});

// ── module_disabled ──────────────────────────────────────────────────────────

describe("module_disabled errors", () => {
  const err = () => new OrkestrError("module_disabled", "module `voice` is disabled", { module: "voice" });

  it("are described as «Module «X» is disabled» in both languages", async () => {
    expect(describeError(err(), "en")).toBe("Module “Voice and Jarvis” is disabled");
    expect(describeError(err(), "ru")).toBe("Модуль «Голос и Джарвис» выключен");
    expect(describeError(new OrkestrError("module_disabled", "x", null), "en")).toBe("This feature's module is disabled");
  });

  it("raise one toast per module with an Enable action", async () => {
    const f = fakeClient(() => ({ modules: [CORE, mod("voice", true)], restartRequired: false }));
    setModulesClientForTests(f.client);
    setModules([CORE, mod("voice", false)]);
    expect(reportModuleDisabled(err())).toBe(true);
    expect(reportModuleDisabled(err())).toBe(false);
    expect(reportModuleDisabled(new OrkestrError("not_found", "x"))).toBe(false);
    render(<Toasts />);
    expect(screen.getByText("Module “Voice and Jarvis” is disabled")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Enable" }));
    await waitFor(() => expect(f.calls).toEqual([["modules.setEnabled", { id: "voice", enabled: true, cascade: false }]]));
    await waitFor(() => expect(isModuleEnabled("voice")).toBe(true));
    // enabled again → a later failure reports anew
    expect(reportModuleDisabled(err())).toBe(true);
  });
});

// ── Settings → Modules ───────────────────────────────────────────────────────

describe("Settings → Modules", () => {
  const LIST = (): ModuleInfo[] => [
    CORE,
    mod("voice", true),
    mod("plugins", true, { requiredBy: ["marketplace"] }),
    mod("marketplace", true, { requires: ["plugins"] }),
    mod("computer", false, { state: "restartRequired" }),
    mod("acme.tools", true, { kind: "external", name: "Acme tools", description: "Lint everything", version: "1.2.0" }),
  ];

  it("lists built-in and external modules with state and dependencies", () => {
    setModules(LIST());
    render(<ModulesSection />);
    expect(screen.getByText("Voice and Jarvis")).toBeTruthy();
    expect(screen.getByText("Acme tools")).toBeTruthy();
    expect(screen.getByText("Lint everything")).toBeTruthy();
    expect(screen.getByText("Requires: Plugins")).toBeTruthy();
    expect(screen.getByText("Needed by: Marketplace")).toBeTruthy();
    expect(screen.getAllByText("Running").length).toBeGreaterThan(0);
    expect(screen.getByText("Restart required", { selector: ".mod-banner__title" })).toBeTruthy();
    // the core row is not a switch; only external modules can be removed
    expect(screen.queryByRole("switch", { name: "Enable “core”" })).toBeNull();
    expect(screen.getAllByRole("button", { name: "Remove" })).toHaveLength(1);
    expect(screen.getByRole("switch", { name: "Enable “Acme tools”" }).getAttribute("aria-checked")).toBe("true");
  });

  it("asks before a cascading disable and then cascades", async () => {
    const f = fakeClient(() => ({ modules: LIST().map((m) => (m.id === "plugins" || m.id === "marketplace" ? { ...m, enabled: false } : m)), restartRequired: false }));
    setModulesClientForTests(f.client);
    setModules(LIST());
    expect(enabledDependents("plugins", LIST())).toEqual(["marketplace"]);
    render(<ModulesSection />);
    fireEvent.click(screen.getByRole("switch", { name: "Enable “Plugins”" }));
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText(/Marketplace/)).toBeTruthy();
    expect(f.calls).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Disable all" }));
    await waitFor(() => expect(f.calls).toEqual([["modules.setEnabled", { id: "plugins", enabled: false, cascade: true }]]));
  });

  it("disables a module without dependents directly", async () => {
    const f = fakeClient(() => ({ modules: LIST(), restartRequired: false }));
    setModulesClientForTests(f.client);
    setModules(LIST());
    render(<ModulesSection />);
    fireEvent.click(screen.getByRole("switch", { name: "Enable “Voice and Jarvis”" }));
    await waitFor(() => expect(f.calls).toEqual([["modules.setEnabled", { id: "voice", enabled: false, cascade: false }]]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("offers no restart button in a plain browser", () => {
    setModules(LIST());
    render(<ModulesSection />);
    expect(screen.queryByRole("button", { name: "Restart" })).toBeNull();
    expect(screen.getByText(/Close Orkestr and open it again/)).toBeTruthy();
  });

  it("restarts the app from the banner after a themed confirmation", async () => {
    const canRestart = vi.spyOn(shellControls, "canRestart").mockReturnValue(true);
    const restart = vi.spyOn(shellControls, "restart").mockResolvedValue(undefined);
    try {
      setModules(LIST());
      render(<ModulesSection />);
      fireEvent.click(screen.getByRole("button", { name: "Restart" }));
      const dialog = await screen.findByRole("alertdialog");
      expect(within(dialog).getByText("Restart Orkestr?")).toBeTruthy();
      expect(restart).not.toHaveBeenCalled();
      fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
      await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
      expect(restart).not.toHaveBeenCalled();

      fireEvent.click(screen.getByRole("button", { name: "Restart" }));
      const again = await screen.findByRole("alertdialog");
      fireEvent.click(within(again).getByRole("button", { name: "Restart" }));
      await waitFor(() => expect(restart).toHaveBeenCalledTimes(1));
    } finally {
      canRestart.mockRestore();
      restart.mockRestore();
    }
  });

  it("restarts a separately running core over RPC and waits for the reconnect", async () => {
    const restartApp = vi.spyOn(shellControls, "restart").mockResolvedValue(undefined);
    const listeners = new Set<(state: string) => void>();
    let infos = 0;
    const f = fakeClient((method) => {
      if (method === "system.info") return { pid: 7, startedAt: infos++ === 0 ? "t0" : "t1" };
      if (method === "system.restart") return { pid: 7 };
      return { modules: LIST() };
    });
    (f.client as unknown as { onStateChange: unknown }).onStateChange = (l: (state: string) => void) => {
      listeners.add(l);
      l("open");
      return () => listeners.delete(l);
    };
    const drive = (state: string) => act(() => [...listeners].forEach((l) => l(state)));
    try {
      useAppStore.getState().setConnection({ mode: "external" });
      setModulesClientForTests(f.client);
      setModules(LIST());
      render(
        <>
          <ModulesSection />
          <Toasts />
        </>,
      );
      expect(screen.getByText(/after the Orkestr service \(orkestrd\) is restarted/)).toBeTruthy();
      fireEvent.click(screen.getByRole("button", { name: "Restart" }));
      const dialog = await screen.findByRole("alertdialog");
      expect(within(dialog).getByText("Restart the Orkestr service?")).toBeTruthy();
      fireEvent.click(within(dialog).getByRole("button", { name: "Restart" }));
      await waitFor(() => expect(f.calls.map(([m]) => m)).toContain("system.restart"));
      expect(await screen.findByText("Restarting the Orkestr service…")).toBeTruthy();
      drive("reconnecting");
      expect(await screen.findByText("Waiting for the Orkestr service to come back…")).toBeTruthy();
      drive("open");
      expect(await screen.findByText("The Orkestr service restarted")).toBeTruthy();
      expect(f.calls.map(([m]) => m).slice(0, 4)).toEqual(["system.info", "system.restart", "system.info", "modules.list"]);
      expect(restartApp).not.toHaveBeenCalled();
    } finally {
      restartApp.mockRestore();
      useAppStore.getState().setConnection({ mode: null });
    }
  });

  it("reports a core that cannot restart itself", async () => {
    const f = fakeClient((method) =>
      method === "system.restart" ? new OrkestrError("conflict", "restart the app instead") : { pid: 7, startedAt: "t0" },
    );
    try {
      useAppStore.getState().setConnection({ mode: "browser" });
      setModulesClientForTests(f.client);
      setModules(LIST());
      render(
        <>
          <ModulesSection />
          <Toasts />
        </>,
      );
      fireEvent.click(screen.getByRole("button", { name: "Restart" }));
      fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Restart" }));
      expect(await screen.findByText("Could not restart Orkestr")).toBeTruthy();
      expect(screen.getByRole("button", { name: "Restart" })).toBeTruthy();
    } finally {
      useAppStore.getState().setConnection({ mode: null });
    }
  });

  it("is read-only against an older core", () => {
    act(() => useModulesStore.getState().patch({ status: "unsupported" }));
    render(<ModulesSection />);
    expect(screen.getByText("This core version does not manage modules: everything is enabled.")).toBeTruthy();
    const sw = screen.getByRole("switch", { name: "Enable “Codex”" });
    expect(sw.hasAttribute("disabled")).toBe(true);
  });
});
