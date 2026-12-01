// Live state of external modules in the desktop UI (Orkestr 2.0, stage 4):
// status bar texts set by a backend (`ModuleStatusItem`), the live module log
// (`ModuleLog`, batched), "Stopped by the emergency stop" with "Start" and its
// notifications, "Waiting for a disabled module" with "Enable …", and a module
// whose backend is starting.
import type { OrkestrClient } from "@orkestr/client";
import type { ExternalModuleStatus, ModuleManifest } from "@orkestr/module-sdk";
import type { Event, ModuleInfo } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { StatusBar } from "../components/StatusBar";
import { statusItemTexts } from "../features/moduleHost/StatusItems";
import { externalCommands, externalStatusBarItems, resetExternalRegistryForTests } from "../features/moduleHost/registry";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { useSecurityStore } from "../features/security/store";
import { applyLanguagePreference } from "../i18n";
import { emergencyStoppedModules, watchEmergencyStoppedModules } from "./emergencyNotices";
import { isExternalActive, stoppedByEmergency, waitingForModules } from "./external";
import { followModuleLog } from "./externalApi";
import { ExternalModuleGate } from "./ModuleGate";
import { ModuleLogsDialog } from "./ModuleLogsDialog";
import { ModulesSection } from "./ModulesSection";
import { resetModulesForTests, setModulesClientForTests, startModulesSync, useModulesStore } from "./store";

// ── fixtures ─────────────────────────────────────────────────────────────────

const MANIFEST: ModuleManifest = {
  id: "acme.hello",
  name: "Hello",
  version: "1.0.0",
  publisher: "Acme",
  description: "Says hello",
  abi: 1,
  backend: { command: "node", args: ["backend/main.mjs"] },
  ui: { entry: "index.html" },
  permissions: [{ capability: "backend", reason: "Runs a Node.js helper" }],
  contributes: {
    panels: [],
    commands: [{ id: "greet", title: "Greet" }],
    settings: [],
    statusBar: [{ id: "hi", text: "Hi there", tooltip: "Manifest tooltip", command: "greet", alignment: "right" }],
    voiceCommands: [],
    menus: [],
  },
  requires: ["dashboards"],
};

function info(over: Partial<ModuleInfo> = {}): ModuleInfo {
  return {
    id: "acme.hello",
    kind: "external",
    enabled: true,
    state: "running",
    requires: ["dashboards"],
    requiredBy: [],
    areas: [],
    version: "1.0.0",
    name: "Hello",
    description: "Says hello",
    error: null,
    ...over,
  };
}

const CORE: ModuleInfo = { ...info({ id: "core", kind: "core", name: null, description: null, requires: [] }) };
const DASHBOARDS = (enabled: boolean): ModuleInfo =>
  info({ id: "dashboards", kind: "builtin", enabled, state: enabled ? "running" : "disabled", name: null, description: null, requires: [] });

function record(over: Partial<ExternalModuleStatus> = {}): ExternalModuleStatus {
  return {
    module: {
      manifest: MANIFEST,
      enabled: true,
      trusted: true,
      sha256: "abc",
      installedAt: "2026-12-01T00:00:00Z",
      updatedAt: "2026-12-01T00:00:00Z",
    },
    state: "running",
    restarts: 0,
    ...over,
  };
}

function setExternal(i: ModuleInfo, r: ExternalModuleStatus = record(), dashboards = true): void {
  act(() => {
    useModulesStore.getState().apply([CORE, DASHBOARDS(dashboards), i]);
    useModulesStore.getState().applyInstalled([r]);
  });
}

/** A client whose `subscribe` handlers the test drives. */
function fakeClient(handler: (method: string, params: unknown) => unknown = () => ({})) {
  const calls: Array<[string, unknown]> = [];
  const handlers: Array<(e: Event) => void> = [];
  const client = {
    call: vi.fn(async (method: string, params: unknown) => {
      calls.push([method, params]);
      return handler(method, params);
    }),
    onStateChange: () => () => undefined,
    subscribe: (_topics: string[], h: (e: Event) => void) => {
      handlers.push(h);
      return () => handlers.splice(handlers.indexOf(h), 1);
    },
  };
  const emit = (kind: string, payload: unknown) => {
    for (const h of [...handlers]) h({ kind, payload } as unknown as Event);
  };
  return { client: client as unknown as OrkestrClient, calls, handlers, emit };
}

beforeEach(async () => {
  resetModulesForTests();
  resetExternalRegistryForTests();
  useNotificationsStore.setState({ items: [], toasts: [], doNotDisturb: false });
  await applyLanguagePreference("en");
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  resetModulesForTests();
});

// ── status bar ───────────────────────────────────────────────────────────────

describe("status bar items updated by the backend", () => {
  it("a ModuleStatusItem event changes text and tooltip at once; the manifest texts come back when it stops", async () => {
    const { client, emit } = fakeClient();
    startModulesSync(client);
    setExternal(info());
    render(<StatusBar />);
    expect(screen.getByText("Hi there")).toBeTruthy();
    act(() => emit("ModuleStatusItem", { moduleId: "acme.hello", id: "hi", text: { en: "Hi ×2", ru: "Привет ×2" }, tooltip: "Two" }));
    const item = screen.getByText("Hi ×2").closest("[data-module-status]") as HTMLElement;
    expect(item.getAttribute("title")).toBe("Two");
    // only the text changes: the tooltip stays
    act(() => emit("ModuleStatusItem", { moduleId: "acme.hello", id: "hi", text: "Hi ×3" }));
    expect((screen.getByText("Hi ×3").closest("[data-module-status]") as HTMLElement).getAttribute("title")).toBe("Two");
    await act(async () => applyLanguagePreference("ru"));
    // a plain string stays as it is in every language
    expect(screen.getByText("Hi ×3")).toBeTruthy();
    // stopped: overrides dropped
    act(() => useModulesStore.getState().apply([CORE, DASHBOARDS(true), info({ state: "stopped" })]));
    expect(useModulesStore.getState().statusItems).toEqual({});
  });

  it("updates of a module that does not run are ignored; an empty tooltip hides the manifest one", () => {
    setExternal(info({ state: "stopped" }), record({ state: "stopped" }));
    act(() => useModulesStore.getState().setStatusItem("acme.hello", "hi", { text: "x" }));
    expect(useModulesStore.getState().statusItems).toEqual({});
    const item = { id: "module:acme.hello/hi", moduleId: "acme.hello", text: "Hi there", tooltip: "Manifest tooltip" };
    expect(statusItemTexts(item, { "acme.hello/hi": { tooltip: "" } }, "en")).toEqual({ text: "Hi there", tooltip: undefined });
    expect(statusItemTexts(item, { "acme.hello/hi": { text: { en: "A", ru: "Б" } } }, "ru")).toEqual({ text: "Б", tooltip: "Manifest tooltip" });
  });
});

// ── live log ─────────────────────────────────────────────────────────────────

describe("live module log", () => {
  it("followModuleLog batches ModuleLog events of one module at most every interval", () => {
    vi.useFakeTimers();
    const { client, emit, handlers } = fakeClient();
    setModulesClientForTests(client);
    const got: Array<[string[], number]> = [];
    const off = followModuleLog("acme.hello", (lines, dropped) => got.push([lines.map((l) => `${l.stream}:${l.line}`), dropped]), 250);
    emit("ModuleLog", { moduleId: "acme.hello", lines: [{ stream: "stdout", line: "a" }], dropped: 0 });
    emit("ModuleLog", { moduleId: "other.mod", lines: [{ stream: "stdout", line: "foreign" }], dropped: 0 });
    emit("ModuleLog", { moduleId: "acme.hello", lines: [{ stream: "stderr", line: "b" }], dropped: 3 });
    expect(got).toEqual([]);
    vi.advanceTimersByTime(250);
    expect(got).toEqual([[["stdout:a", "stderr:b"], 3]]);
    vi.advanceTimersByTime(1000);
    expect(got).toHaveLength(1);
    off();
    expect(handlers).toHaveLength(0);
  });

  it("the log dialog shows the snapshot, then appends new lines live", async () => {
    const { client, emit } = fakeClient((method) => (method === "modules.logs" ? { lines: [{ stream: "stdout", line: "first" }] } : {}));
    setModulesClientForTests(client);
    render(<ModuleLogsDialog moduleId="acme.hello" name="Hello" onClose={() => undefined} />);
    await screen.findByText("first");
    act(() => emit("ModuleLog", { moduleId: "acme.hello", lines: [{ stream: "stderr", line: "second" }], dropped: 2 }));
    await screen.findByText("second", undefined, { timeout: 2000 });
    expect(screen.getByText(/2 lines were skipped/)).toBeTruthy();
  });
});

// ── emergency stop ───────────────────────────────────────────────────────────

describe("external modules stopped by the emergency stop", () => {
  const stopped = () =>
    setExternal(info({ state: "stopped", error: "stopped by the emergency stop" }), record({ state: "stopped", stopReason: "emergencyStop" }));

  it("are labelled in Settings → Modules with a Start button", async () => {
    const { client, calls } = fakeClient((method) =>
      method === "modules.start"
        ? { module: info(), status: record() }
        : method === "modules.list"
          ? { modules: [CORE, DASHBOARDS(true), info()] }
          : { modules: [] },
    );
    setModulesClientForTests(client);
    stopped();
    expect(stoppedByEmergency(info({ state: "stopped" }))).toBe(true);
    render(<ModulesSection />);
    expect(screen.getByText(/Stopped by the emergency stop/)).toBeTruthy();
    // the raw core text is not shown next to the translation
    expect(screen.queryByText(/stopped by the emergency stop$/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(calls.some(([m, p]) => m === "modules.start" && (p as { id: string }).id === "acme.hello")).toBe(true));
  });

  it("get a notification with Start, and an offer to start again once the emergency stop is lifted", async () => {
    const { client, calls } = fakeClient((method) => (method === "modules.start" ? { module: info(), status: record() } : { modules: [] }));
    setModulesClientForTests(client);
    act(() => useSecurityStore.getState().setFlags({ ...useSecurityStore.getState().flags, allStopped: true }));
    setExternal(info());
    const off = watchEmergencyStoppedModules();
    stopped();
    expect(emergencyStoppedModules()).toEqual(["acme.hello"]);
    const warn = useNotificationsStore.getState().items.find((n) => n.level === "Warning");
    expect(warn?.title).toBe("Stopped by the emergency stop: Hello");
    expect(warn?.action?.label).toBe("Start");
    // the same stop is not reported twice
    stopped();
    expect(useNotificationsStore.getState().items.filter((n) => n.level === "Warning")).toHaveLength(1);
    act(() => useSecurityStore.getState().setFlags({ ...useSecurityStore.getState().flags, allStopped: false }));
    const lifted = useNotificationsStore.getState().items.find((n) => n.title === "Emergency stop lifted");
    expect(lifted?.body).toContain("Hello");
    await act(async () => lifted?.action?.run());
    expect(calls.filter(([m]) => m === "modules.start")).toHaveLength(1);
    off();
  });
});

// ── waiting for a built-in module ────────────────────────────────────────────

describe("an external module waiting for a disabled built-in module", () => {
  it("says so, hides Start and offers to enable the requirement", async () => {
    const { client, calls } = fakeClient((method) =>
      method === "modules.setEnabled" ? { modules: [CORE, DASHBOARDS(true), info()], restartRequired: false } : { modules: [] },
    );
    setModulesClientForTests(client);
    setExternal(info({ state: "failed", error: "waiting for disabled module(s): dashboards" }), record({ state: "stopped" }), false);
    expect(waitingForModules(info(), useModulesStore.getState().modules)).toEqual(["dashboards"]);
    render(<ModulesSection />);
    expect(screen.getByText(/Waiting for a disabled module: Dashboards/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Enable Dashboards" }));
    await waitFor(() => expect(calls).toContainEqual(["modules.setEnabled", { id: "dashboards", enabled: true, cascade: false }]));
  });
});

// ── starting ─────────────────────────────────────────────────────────────────

describe("an external module whose backend is starting", () => {
  it("contributes nothing until it runs", () => {
    setExternal(info({ state: "starting" }), record({ state: "starting" }));
    const s = useModulesStore.getState();
    expect(isExternalActive(s.modules.find((m) => m.id === "acme.hello"))).toBe(false);
    expect(externalCommands(s)).toEqual([]);
    expect(externalStatusBarItems(s)).toEqual([]);
    setExternal(info(), record());
    expect(externalCommands().map((c) => c.id)).toEqual(["module:acme.hello/greet"]);
    expect(externalStatusBarItems()).toHaveLength(1);
  });

  it("Settings → Modules says «Starting…» and offers neither Start nor Stop", () => {
    setModulesClientForTests(fakeClient().client);
    setExternal(info({ state: "starting" }), record({ state: "starting" }));
    render(<ModulesSection />);
    expect(screen.getAllByText("Starting…").length).toBeGreaterThan(0);
    expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
    const pending = screen.getByRole("button", { name: /Starting…/ });
    expect((pending as HTMLButtonElement).disabled).toBe(true);
  });

  it("an open panel waits with «starting…» instead of offering Start, then shows the page", () => {
    setExternal(info({ state: "starting" }), record({ state: "starting" }));
    render(
      <ExternalModuleGate moduleId="acme.hello" title="Greeter">
        <div>page</div>
      </ExternalModuleGate>,
    );
    expect(screen.getByText("Module “Hello” is starting…")).toBeTruthy();
    expect(screen.getByText("“Greeter” opens as soon as the module is running.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
    expect(screen.queryByText("page")).toBeNull();
    setExternal(info(), record());
    expect(screen.getByText("page")).toBeTruthy();
  });

  it("is labelled in Russian too", async () => {
    await applyLanguagePreference("ru");
    setExternal(info({ state: "starting" }), record({ state: "starting" }));
    render(
      <ExternalModuleGate moduleId="acme.hello">
        <div>page</div>
      </ExternalModuleGate>,
    );
    expect(screen.getByText("Модуль «Hello» запускается…")).toBeTruthy();
  });
});
