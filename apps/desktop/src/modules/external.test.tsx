// External modules in the desktop UI (Orkestr 2.0, stage 4): contributions in
// the app registries (panels, palette, settings, status bar, menus, voice),
// hiding when a module is off / stopped / quarantined, the install prompt
// (`modules.inspect` → explicit confirmation with `acceptedSha256`), removal
// with a themed confirmation, and module commands / voice → `modules.invoke`.
import type { OrkestrClient } from "@orkestr/client";
import type { ExternalModuleStatus, ModuleManifest, ModulePreview } from "@orkestr/module-sdk";
import type { ModuleInfo, VoiceConfig } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { StatusBar } from "../components/StatusBar";
import { registerWorkspace } from "../components/workspaceActions";
import { availableCommands } from "../features/commands/registry";
import { ModuleMenu } from "../features/moduleHost/ModuleMenu";
import { dockPanelId, externalMenuItems, externalStatusBarItems, resetExternalRegistryForTests } from "../features/moduleHost/registry";
import { matchModuleVoiceCommand, runModuleVoiceCommand } from "../features/moduleHost/voice";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { visibleSections } from "../features/settings/sections";
import { setVoiceDeps, simulateTranscript } from "../features/voice/controller";
import type { VoiceDeps } from "../features/voice/pipeline/executor";
import { useVoiceStore } from "../features/voice/store";
import { VOICE_ENGINE_DEFAULTS } from "../features/voice/testConfig";
import { libraryEntries, searchEntries } from "../features/windowLibrary/catalog";
import { applyLanguagePreference } from "../i18n";
import { availablePanels, getPanel, isPanelAvailable } from "../panels/registry";
import { InstallModuleDialog } from "./InstallModuleDialog";
import { PanelBody } from "./ModuleGate";
import { ModulesSection } from "./ModulesSection";
import { resetModulesForTests, setModulesClientForTests, useModulesStore } from "./store";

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
  permissions: [
    { capability: "backend", reason: "Runs a Node.js helper" },
    { capability: "rpcRead", scope: "projects.list", reason: "Shows your projects" },
    { capability: "rpcWrite", scope: "layouts.*", reason: "Saves a layout" },
    { capability: "notifications", reason: "Greeting toast" },
  ],
  contributes: {
    panels: [{ id: "main", title: { en: "Hello panel", ru: "Панель привета" }, icon: "hand" }],
    commands: [
      { id: "open", title: "Open Hello", panel: "main" },
      { id: "greet", title: { en: "Greet", ru: "Поприветствовать" } },
    ],
    settings: [{ id: "general", title: "Hello settings", entry: "settings.html" }],
    statusBar: [{ id: "hi", text: "Hi there", command: "greet", alignment: "right" }],
    voiceCommands: [{ phrases: ["say hello", "скажи привет"], command: "greet" }],
    menus: [
      { location: "tools", command: "open" },
      { location: "panelContext", command: "greet" },
    ],
  },
  requires: [],
};

function info(over: Partial<ModuleInfo> = {}): ModuleInfo {
  return {
    id: "acme.hello",
    kind: "external",
    enabled: true,
    state: "running",
    requires: [],
    requiredBy: [],
    areas: [],
    version: "1.0.0",
    name: "Hello",
    description: "Says hello",
    error: null,
    ...over,
  };
}

const CORE: ModuleInfo = { ...info({ id: "core", kind: "core", name: null, description: null }) };

function record(over: Partial<ExternalModuleStatus> = {}, quarantined?: string): ExternalModuleStatus {
  return {
    module: {
      manifest: MANIFEST,
      enabled: true,
      trusted: true,
      sha256: "abc",
      signerKeyId: "acme-1",
      signerFingerprint: "aa11bb22cc33dd44",
      installedAt: "2026-12-01T00:00:00Z",
      updatedAt: "2026-12-01T00:00:00Z",
      ...(quarantined === undefined ? {} : { quarantined }),
    },
    state: "running",
    restarts: 0,
    ...over,
  };
}

function setExternal(i: ModuleInfo, r: ExternalModuleStatus | null = record()): void {
  act(() => {
    useModulesStore.getState().apply([CORE, i]);
    useModulesStore.getState().applyInstalled(r ? [r] : []);
  });
}

type Call = [string, unknown];

function fakeClient(handler: (method: string, params: unknown) => unknown) {
  const calls: Call[] = [];
  const client = {
    call: vi.fn(async (method: string, params: unknown) => {
      calls.push([method, params]);
      const r = handler(method, params);
      if (r instanceof Error) throw r;
      return r;
    }),
    onStateChange: () => () => undefined,
    subscribe: () => () => undefined,
  };
  return { client: client as unknown as OrkestrClient, calls };
}

const DOCK_ID = "ext_acme_hello__main";

beforeEach(async () => {
  resetModulesForTests();
  resetExternalRegistryForTests();
  useNotificationsStore.setState({ items: [], toasts: [], doNotDisturb: false });
  await applyLanguagePreference("en");
});

afterEach(() => {
  cleanup();
  registerWorkspace(null);
  resetModulesForTests();
});

// ── registration ─────────────────────────────────────────────────────────────

describe("contributions of a running external module", () => {
  it("join the dock / palette panel list, the Window Library and the panel lookup", () => {
    setExternal(info());
    const panel = availablePanels().find((p) => p.id === DOCK_ID);
    expect(panel?.title).toBe("Hello panel");
    expect(panel?.external).toMatchObject({ moduleId: "acme.hello", viewId: "main" });
    expect(isPanelAvailable(DOCK_ID)).toBe(true);
    expect(getPanel(DOCK_ID)).toBe(panel);
    const entry = libraryEntries().find((e) => e.id === DOCK_ID);
    expect(entry?.category).toBe("ecosystem");
    // found by its Russian title too
    expect(searchEntries(libraryEntries(), "привета", "en").map((h) => h.entry.id)).toContain(DOCK_ID);
  });

  it("dock ids are valid layout panel ids (long ones are hashed)", () => {
    expect(dockPanelId("acme.hello", "main")).toBe(DOCK_ID);
    const long = dockPanelId("averyveryverylongpublisher.averyveryverylongmodulename", "a-very-long-panel-name");
    expect(long).toMatch(/^[a-zA-Z][a-zA-Z0-9_-]{0,47}$/);
    expect(long.startsWith("ext_")).toBe(true);
  });

  it("join the palette, settings, status bar and menus", () => {
    setExternal(info());
    const ids = availableCommands().map((c) => c.id);
    expect(ids).toEqual(expect.arrayContaining(["module:acme.hello/open", "module:acme.hello/greet"]));
    expect(visibleSections().map((s) => s.id)).toContain("module:acme.hello/general");
    expect(externalStatusBarItems().map((s) => s.text)).toEqual(["Hi there"]);
    expect(externalMenuItems().map((m) => [m.location, m.title])).toEqual([
      ["tools", "Open Hello"],
      ["panelContext", "Greet"],
    ]);
    render(
      <>
        <StatusBar />
        <ModuleMenu />
      </>,
    );
    expect(screen.getByRole("button", { name: "Hi there" })).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: "Modules" }));
    expect(screen.getByRole("menuitem", { name: /Open Hello/ })).toBeTruthy();
  });

  it("follow the UI language", async () => {
    setExternal(info());
    await act(async () => {
      await applyLanguagePreference("ru");
    });
    expect(availablePanels().find((p) => p.id === DOCK_ID)?.title).toBe("Панель привета");
    expect(availableCommands().find((c) => c.id === "module:acme.hello/greet")?.title).toBe("Поприветствовать");
  });

  it("run: a panel command opens the panel, others call the backend (modules.invoke)", async () => {
    const f = fakeClient(() => ({ result: "hi" }));
    setModulesClientForTests(f.client);
    setExternal(info());
    const openPanel = vi.fn();
    registerWorkspace({ openPanel, resetLayout: () => undefined, toggleMaximize: () => undefined });
    const cmds = availableCommands();
    await cmds.find((c) => c.id === "module:acme.hello/open")?.run({ projectId: null });
    expect(openPanel).toHaveBeenCalledWith(DOCK_ID);
    await cmds.find((c) => c.id === "module:acme.hello/greet")?.run({ projectId: null });
    expect(f.calls).toEqual([["modules.invoke", { moduleId: "acme.hello", method: "command:greet", params: {} }]]);
    // the status bar item runs its command too
    render(<StatusBar />);
    fireEvent.click(screen.getByRole("button", { name: "Hi there" }));
    await waitFor(() => expect(f.calls).toHaveLength(2));
  });
});

// ── hiding ───────────────────────────────────────────────────────────────────

describe("contributions disappear", () => {
  const nothing = () => {
    expect(availablePanels().some((p) => p.id === DOCK_ID)).toBe(false);
    expect(isPanelAvailable(DOCK_ID)).toBe(false);
    expect(availableCommands().some((c) => c.id.startsWith("module:"))).toBe(false);
    expect(visibleSections().some((s) => s.id.startsWith("module:"))).toBe(false);
    expect(externalStatusBarItems()).toEqual([]);
    expect(externalMenuItems()).toEqual([]);
    expect(matchModuleVoiceCommand("say hello")).toBeNull();
    expect(libraryEntries().some((e) => e.id === DOCK_ID)).toBe(false);
  };

  it("when the module is disabled", () => {
    setExternal(info({ enabled: false, state: "disabled" }));
    nothing();
  });

  it("while it is stopped", () => {
    setExternal(info({ state: "stopped" }), record({ state: "stopped" }));
    nothing();
  });

  it("while it is quarantined", () => {
    setExternal(info({ state: "failed" }), record({ state: "quarantined" }, "crashed 3 times"));
    nothing();
  });

  it("and come back live when it runs again", () => {
    setExternal(info({ enabled: false, state: "disabled" }));
    nothing();
    setExternal(info());
    expect(availablePanels().some((p) => p.id === DOCK_ID)).toBe(true);
  });

  it("an open panel shows the module placeholder instead of the page", async () => {
    setExternal(info());
    const def = getPanel(DOCK_ID);
    expect(def).toBeDefined();
    if (!def) return;
    setExternal(info({ enabled: false, state: "disabled" }));
    const { unmount } = render(<PanelBody def={def} projectId={null} />);
    expect(screen.getByText("Module “Hello” is disabled")).toBeTruthy();
    expect(document.querySelector("iframe")).toBeNull();
    unmount();
    // enabled but stopped → "not running" with Start
    setExternal(info({ state: "stopped" }), record({ state: "stopped" }));
    render(<PanelBody def={def} projectId={null} />);
    expect(screen.getByText("Module “Hello” is not running")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Start" })).toBeTruthy();
  });

  it("a quarantined module's panel offers to lift the quarantine (modules.start)", async () => {
    const f = fakeClient((method) => (method === "modules.list" ? { modules: [CORE, info()] } : method === "modules.installed" ? { modules: [record()] } : { module: info(), status: record() }));
    setModulesClientForTests(f.client);
    setExternal(info());
    const def = getPanel(DOCK_ID);
    if (!def) throw new Error("panel missing");
    setExternal(info({ state: "failed" }), record({ state: "quarantined" }, "crashed 3 times"));
    render(<PanelBody def={def} projectId={null} />);
    expect(screen.getByText(/crashed 3 times/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Lift quarantine and enable again" }));
    await waitFor(() => expect(f.calls[0]).toEqual(["modules.start", { id: "acme.hello" }]));
  });
});

// ── install ──────────────────────────────────────────────────────────────────

const PREVIEW: ModulePreview = {
  manifest: MANIFEST,
  sha256: "deadbeef",
  trusted: false,
  signerKeyId: "dev-key",
  signerFingerprint: "0011223344556677",
};

describe("install from a file", () => {
  function installClient(preview: ModulePreview = PREVIEW) {
    return fakeClient((method) => {
      switch (method) {
        case "modules.inspect":
          return preview;
        case "modules.install":
          return { module: info({ enabled: false, state: "disabled" }), status: record() };
        case "modules.setEnabled":
          return { modules: [CORE, info()], restartRequired: false };
        case "modules.list":
          return { modules: [CORE, info()] };
        case "modules.installed":
          return { modules: [record()] };
        default:
          return new Error(`unexpected ${method}`);
      }
    });
  }

  async function openPreview() {
    const onClose = vi.fn();
    render(<InstallModuleDialog onClose={onClose} />);
    fireEvent.change(screen.getByLabelText("Module package"), { target: { value: "C:\\mods\\hello.orkm" } });
    fireEvent.click(screen.getByRole("button", { name: "Check package" }));
    await screen.findByText("Install “Hello”?");
    return onClose;
  }

  it("shows name, publisher, version, signer, warning, permissions in plain words and contributions", async () => {
    const f = installClient();
    setModulesClientForTests(f.client);
    act(() => useModulesStore.getState().apply([CORE]));
    await openPreview();
    expect(f.calls).toEqual([["modules.inspect", { path: "C:\\mods\\hello.orkm" }]]);
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText("Hello")).toBeTruthy();
    expect(within(dialog).getByText("Acme")).toBeTruthy();
    expect(within(dialog).getByText("1.0.0")).toBeTruthy();
    expect(within(dialog).getByText("0011 2233 4455 6677")).toBeTruthy();
    expect(within(dialog).getByText(/Signed by an unknown key/)).toBeTruthy();
    expect(within(dialog).getByText("Run its own program on this computer")).toBeTruthy();
    expect(within(dialog).getByText("Read Orkestr data: projects.list")).toBeTruthy();
    expect(within(dialog).getByText("Read and change Orkestr data: everything in “layouts”")).toBeTruthy();
    expect(within(dialog).getByText("Show notifications")).toBeTruthy();
    expect(within(dialog).getByText("Shows your projects")).toBeTruthy();
    expect(within(dialog).getByText("Panels: Hello panel")).toBeTruthy();
    expect(within(dialog).getByText(/Voice commands: «say hello», «скажи привет»/)).toBeTruthy();
  });

  it("names the modules a package requires instead of showing their ids", async () => {
    const f = installClient({ ...PREVIEW, manifest: { ...PREVIEW.manifest, requires: ["dashboards", "acme.other"] } });
    setModulesClientForTests(f.client);
    act(() => useModulesStore.getState().apply([CORE]));
    await openPreview();
    expect(within(screen.getByRole("dialog")).getByText("Requires: Dashboards, acme.other")).toBeTruthy();
  });

  it("installs exactly the inspected package after explicit confirmation, then enables it", async () => {
    const f = installClient();
    setModulesClientForTests(f.client);
    act(() => useModulesStore.getState().apply([CORE]));
    const onClose = await openPreview();
    const install = screen.getByRole("button", { name: "Install" }) as HTMLButtonElement;
    // untrusted: the risk must be acknowledged first
    expect(install.disabled).toBe(true);
    fireEvent.click(screen.getByLabelText("I understand the risk and want to install it anyway"));
    expect(install.disabled).toBe(false);
    fireEvent.click(install);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(f.calls[0]?.[0]).toBe("modules.inspect");
    expect(f.calls[1]).toEqual(["modules.install", { path: "C:\\mods\\hello.orkm", acceptedSha256: "deadbeef" }]);
    expect(f.calls[2]).toEqual(["modules.setEnabled", { id: "acme.hello", enabled: true, cascade: false }]);
    expect(useNotificationsStore.getState().toasts.some((t) => /Module “Hello” 1\.0\.0 installed/.test(t.title))).toBe(true);
  });

  it("a trusted package needs no acknowledgement", async () => {
    const f = installClient({ ...PREVIEW, trusted: true });
    setModulesClientForTests(f.client);
    await openPreview();
    expect(screen.getByText("Signed by a trusted publisher.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Install" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("refusing installs nothing", async () => {
    const f = installClient();
    setModulesClientForTests(f.client);
    const onClose = await openPreview();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalled();
    expect(f.calls.map((c) => c[0])).toEqual(["modules.inspect"]);
  });

  it("shows an inspect failure inline", async () => {
    const f = fakeClient(() => new Error("bad signature"));
    setModulesClientForTests(f.client);
    render(<InstallModuleDialog onClose={() => undefined} />);
    fireEvent.change(screen.getByLabelText("Module package"), { target: { value: "x.orkm" } });
    fireEvent.click(screen.getByRole("button", { name: "Check package" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Install" })).toBeNull();
  });
});

// ── Settings → Modules: external rows ───────────────────────────────────────

describe("Settings → Modules, external modules", () => {
  it("are listed next to built-in ones with start / stop, log and remove", () => {
    setExternal(info());
    render(<ModulesSection />);
    expect(screen.getByText("Hello")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Log" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Install from file…" })).toBeTruthy();
  });

  it("show the quarantine reason with “Lift quarantine and enable again”", async () => {
    const f = fakeClient((method) => (method === "modules.list" ? { modules: [CORE, info()] } : method === "modules.installed" ? { modules: [record()] } : { module: info(), status: record() }));
    setModulesClientForTests(f.client);
    setExternal(info({ state: "failed" }), record({ state: "quarantined" }, "crashed 3 times"));
    render(<ModulesSection />);
    expect(screen.getByText("Quarantine")).toBeTruthy();
    expect(screen.getByText(/Stopped after repeated crashes: crashed 3 times/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Lift quarantine and enable again" }));
    await waitFor(() => expect(f.calls[0]).toEqual(["modules.start", { id: "acme.hello" }]));
  });

  it("removal asks in a themed dialog, then uninstalls; cancelling keeps the module", async () => {
    const f = fakeClient((method) => (method === "modules.uninstall" ? { modules: [CORE] } : method === "modules.list" ? { modules: [CORE] } : { modules: [] }));
    setModulesClientForTests(f.client);
    setExternal(info());
    render(<ModulesSection />);
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    let dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText("Remove “Hello”?")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(f.calls).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(f.calls[0]).toEqual(["modules.uninstall", { id: "acme.hello" }]));
    await waitFor(() => expect(screen.queryByText("Hello")).toBeNull());
    expect(availablePanels().some((p) => p.id === DOCK_ID)).toBe(false);
  });

  it("start / stop call the module host", async () => {
    const f = fakeClient((method) => (method === "modules.list" ? { modules: [CORE, info()] } : method === "modules.installed" ? { modules: [record()] } : { module: info(), status: record() }));
    setModulesClientForTests(f.client);
    setExternal(info());
    render(<ModulesSection />);
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await waitFor(() => expect(f.calls[0]).toEqual(["modules.stop", { id: "acme.hello" }]));
  });

  it("the log dialog reads modules.logs", async () => {
    const f = fakeClient(() => ({ lines: [{ stream: "stdout", line: "hello from backend" }, { stream: "stderr", line: "oops" }] }));
    setModulesClientForTests(f.client);
    setExternal(info());
    render(<ModulesSection />);
    fireEvent.click(screen.getByRole("button", { name: "Log" }));
    expect(await screen.findByText("hello from backend")).toBeTruthy();
    expect(f.calls[0]).toEqual(["modules.logs", { id: "acme.hello" }]);
  });
});

// ── voice ────────────────────────────────────────────────────────────────────

describe("module voice commands", () => {
  it("match exact phrases (after the wake word, any case / punctuation)", () => {
    setExternal(info());
    expect(matchModuleVoiceCommand("Jarvis, say hello!")?.command).toBe("module:acme.hello/greet");
    expect(matchModuleVoiceCommand("Скажи привет")?.command).toBe("module:acme.hello/greet");
    expect(matchModuleVoiceCommand("say hello to everyone")).toBeNull();
  });

  it("run the module command through modules.invoke", async () => {
    const f = fakeClient(() => ({ result: null }));
    setModulesClientForTests(f.client);
    setExternal(info());
    const r = await runModuleVoiceCommand("say hello");
    expect(r).toMatchObject({ matched: true, ok: true });
    expect(f.calls).toEqual([["modules.invoke", { moduleId: "acme.hello", method: "command:greet", params: {} }]]);
  });

  it("are routed by the voice pipeline before its own intents", async () => {
    const f = fakeClient(() => ({ result: null }));
    setModulesClientForTests(f.client);
    setExternal(info());
    const deps = { activeProjectId: () => null, listAgents: async () => [], pendingApprovals: () => [] } as unknown as VoiceDeps;
    setVoiceDeps(deps);
    const config = {
      enabled: true,
      sttEngine: "Disabled",
      sttConsent: null,
      ttsEngine: "System",
      ttsConsentAt: null,
      cloudProviderId: null,
      language: "auto",
      inputDeviceId: null,
      pushToTalkHotkey: "Ctrl+Space",
      spokenReplies: false,
      naturalReplies: false,
      systemVoice: null,
      cloudVoice: "alloy",
      ratePct: 100,
      pitchPct: 100,
      wake: { enabled: false, phrase: "Jarvis", phrases: ["Jarvis"], sensitivity: 50, cpuBudgetPct: 2, pauseOnBatterySaver: true },
      notifications: {
        enabled: true,
        quietHours: { enabled: false, start: "22:00", end: "08:00" },
        taskCompleted: true,
        taskFailed: true,
        approvalNeeded: true,
        buildFailed: true,
        budgetThreshold: true,
        deployFinished: true,
      },
      sound: { enabled: false, volumePct: 55, preset: "Auto", muteInDnd: true },
      agentVoices: {},
      ...VOICE_ENGINE_DEFAULTS,
    } satisfies VoiceConfig;
    useVoiceStore.setState({ config, phase: "idle", reply: null, transcript: "" });
    try {
      await simulateTranscript("Jarvis, say hello");
      expect(f.calls).toEqual([["modules.invoke", { moduleId: "acme.hello", method: "command:greet", params: {} }]]);
      expect(useVoiceStore.getState().reply?.text).toBe("Done: Hello.");
    } finally {
      setVoiceDeps(null);
    }
  });
});
