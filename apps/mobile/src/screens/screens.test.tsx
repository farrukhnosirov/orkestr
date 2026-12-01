import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";
import { OrkestrError, nobleCrypto, setRemoteCrypto } from "@orkestr/client";
import type { Event } from "@orkestr/protocol";

import { moduleDisabledCode } from "../core";
import i18n from "../i18n";
import { errorText } from "../i18n/errorText";
import { buildLinking, linkingConfig } from "../navigation/RootNavigator";
import { approval, fakeClient, stepUpRequired } from "../test/fakeClient";
import { handleNotificationTap } from "../navigation/types";
import { makeDeps, renderScreen } from "../test/renderScreen";
import { ApprovalDetailScreen, ApprovalsScreen } from "./ApprovalsScreen";
import EditorScreen from "./EditorScreen";
import HomeScreen from "./HomeScreen";
import LoginScreen from "./LoginScreen";
import PairingScreen from "./PairingScreen";
import ReviewScreen from "./ReviewScreen";
import SettingsScreen from "./SettingsScreen";

/** The QR scanner's callback, as the camera would call it on every frame. */
let mockScan: ((r: { data: string }) => void) | null = null;
jest.mock("expo-camera", () => ({
  CameraView: (p: { onBarcodeScanned: (r: { data: string }) => void }) => {
    mockScan = p.onBarcodeScanned;
    return null;
  },
  useCameraPermissions: () => [{ granted: true }, jest.fn()],
}));

beforeAll(() => setRemoteCrypto(nobleCrypto()));

const monitoringFakes = {
  "dashboard.snapshot": {
    projects: [],
    totals: { projects: 1, activeAgents: 2, totalAgents: 3, runningTasks: 4, failedTasks: 0, pendingApprovals: 1, liveRuns: 0 },
  },
  "nodes.list": { nodes: [{ id: "n1", name: "workstation" }] },
  "nodes.resources": { sample: { cpuPercent: 12.4, memoryUsedBytes: 8 * 1024 ** 3, memoryTotalBytes: 32 * 1024 ** 3 }, intervalMs: 2000 },
  "agents.list": { agents: [{ id: "ag1", name: "backend-dev", state: "Coding", activity: null }] },
  "approvals.list": { approvals: [approval()] },
  "emergency.status": { flags: { allStopped: false }, activeAgents: 2 },
  "emergency.stopAll": { agentsStopped: 2, otherStopped: 0, approvalsCancelled: 1, flags: { allStopped: true } },
};

describe("Home / monitoring", () => {
  it("renders monitoring data", async () => {
    const client = fakeClient(monitoringFakes);
    const { deps } = makeDeps(client);
    await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    expect(await screen.findByTestId("stat-activeAgents", {}, { timeout: 5000 })).toHaveTextContent("2");
    expect(screen.getByTestId("stat-runningTasks")).toHaveTextContent("4");
    expect(screen.getByText("backend-dev")).toBeTruthy();
    expect(screen.getByText(/CPU 12%/)).toBeTruthy();
    expect(screen.getByText("workstation")).toBeTruthy();
  });

  it("emergency stop needs confirmation", async () => {
    const client = fakeClient(monitoringFakes);
    const { deps } = makeDeps(client);
    await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    await screen.findByTestId("stat-activeAgents");
    await fireEvent.press(screen.getByTestId("emergency-stop"));
    expect(client.calls.some((c) => c.method === "emergency.stopAll")).toBe(false);
    await fireEvent.press(await screen.findByTestId("confirm-cancel"));
    expect(client.calls.some((c) => c.method === "emergency.stopAll")).toBe(false);
    await fireEvent.press(screen.getByTestId("emergency-stop"));
    await fireEvent.press(await screen.findByTestId("confirm-confirm"));
    await waitFor(() => expect(client.calls.filter((c) => c.method === "emergency.stopAll")).toHaveLength(1));
    expect(await screen.findByTestId("home-notice")).toHaveTextContent("Stopped. Agents stopped: 2.");
  });
});

describe("Home subscriptions", () => {
  it("refreshes on events again after leaving and returning to the overview", async () => {
    const client = fakeClient(monitoringFakes);
    const { deps } = makeDeps(client);
    const first = await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    await screen.findByTestId("stat-activeAgents");
    await first.unmount();
    await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    await screen.findByTestId("stat-activeAgents");
    const before = client.calls.filter((c) => c.method === "dashboard.snapshot").length;
    await act(async () => client.emit({ kind: "ApprovalRequested", payload: { approval: approval() } } as unknown as Event));
    await waitFor(() => expect(client.calls.filter((c) => c.method === "dashboard.snapshot").length).toBeGreaterThan(before));
  });

  it("shows agent states in the interface language", async () => {
    const client = fakeClient(monitoringFakes);
    const { deps } = makeDeps(client);
    await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    expect(await screen.findByText("Coding")).toBeTruthy();
  });
});

describe("Editor", () => {
  it("saves the open file, not whatever the path field says now", async () => {
    const client = fakeClient({
      "projects.list": { projects: [{ id: "p1", name: "Backend" }] },
      "files.read": (p: Record<string, unknown>) => ({ path: p.path, content: "one", binary: false, hash: "h1", readonly: false }),
      "files.write": { hash: "h2" },
    });
    const { deps } = makeDeps(client);
    await renderScreen(EditorScreen, { params: { coreId: "c", projectId: "p1", path: "a.txt" } }, deps);
    await fireEvent.press(await screen.findByTestId("editor-open"));
    await fireEvent.changeText(await screen.findByTestId("editor-content"), "two");
    await fireEvent.changeText(screen.getByTestId("editor-path"), "b.txt");
    await fireEvent.press(screen.getByTestId("editor-save"));
    await waitFor(() => expect(client.calls.find((c) => c.method === "files.write")?.params).toEqual({ projectId: "p1", path: "a.txt", content: "two", expectedHash: "h1" }));
  });

  it("asks before opening another file over unsaved text", async () => {
    const client = fakeClient({
      "projects.list": { projects: [{ id: "p1", name: "Backend" }] },
      "files.read": (p: Record<string, unknown>) => ({ path: p.path, content: `text of ${String(p.path)}`, binary: false, hash: "h", readonly: false }),
    });
    const { deps } = makeDeps(client);
    await renderScreen(EditorScreen, { params: { coreId: "c", projectId: "p1", path: "a.txt" } }, deps);
    await fireEvent.press(await screen.findByTestId("editor-open"));
    await fireEvent.changeText(await screen.findByTestId("editor-content"), "draft");
    await fireEvent.changeText(screen.getByTestId("editor-path"), "b.txt");
    await fireEvent.press(screen.getByTestId("editor-open"));
    await fireEvent.press(await screen.findByTestId("editor-discard-cancel"));
    expect(screen.getByTestId("editor-content")).toHaveDisplayValue("draft");
    expect(client.calls.filter((c) => c.method === "files.read")).toHaveLength(1);
    await fireEvent.press(screen.getByTestId("editor-open"));
    await fireEvent.press(await screen.findByTestId("editor-discard-confirm"));
    await waitFor(() => expect(screen.getByTestId("editor-content")).toHaveDisplayValue("text of b.txt"));
  });
});

describe("Review", () => {
  it("says when a long diff is cut", async () => {
    const patch = Array.from({ length: 450 }, (_, i) => `+line ${i}`).join("\n");
    const client = fakeClient({
      "projects.list": { projects: [{ id: "p1", name: "Backend" }] },
      "vcs.diff": { files: [{ path: "big.rs", patch }], additions: 450, deletions: 0 },
    });
    const { deps } = makeDeps(client);
    await renderScreen(ReviewScreen, { params: { coreId: "c" } }, deps);
    await fireEvent.press(await screen.findByTestId("review-tab-diff"));
    expect(await screen.findByTestId("diff-truncated-0")).toHaveTextContent(/50 more lines/);
  });
});

describe("Login", () => {
  it("release builds do not prefill the emulator gateway address", async () => {
    const dev = (global as { __DEV__?: boolean }).__DEV__;
    (global as { __DEV__?: boolean }).__DEV__ = false;
    try {
      const { deps } = makeDeps(null);
      await renderScreen(LoginScreen, {}, deps);
      expect(screen.getByTestId("login-gateway-url")).toHaveDisplayValue("");
    } finally {
      (global as { __DEV__?: boolean }).__DEV__ = dev;
    }
  });
});

describe("deep links", () => {
  const offer = "orkestr-pair:{}";
  const path = `pair?offer=${encodeURIComponent(offer)}`;

  it("signed out: a pairing link opens sign-in and keeps the offer", () => {
    const state = buildLinking(() => false).getStateFromPath?.(path, { screens: linkingConfig.screens } as never);
    expect(state?.routes).toEqual([{ name: "Login", params: { offer } }]);
  });

  it("signed in: the pairing screen opens on top of the computers list", () => {
    const state = buildLinking(() => true).getStateFromPath?.(path, { screens: linkingConfig.screens } as never);
    expect(state?.routes.map((r) => r.name)).toEqual(["Cores", "Pairing"]);
  });
});

describe("Approvals", () => {
  it("lists pending approvals and opens the detail", async () => {
    const client = fakeClient({ "approvals.list": { approvals: [approval()] } });
    const { deps } = makeDeps(client);
    const { navigation } = await renderScreen(ApprovalsScreen, { params: { coreId: "c" } }, deps);
    await fireEvent.press(await screen.findByTestId("approval-a-1"));
    expect(navigation.navigate).toHaveBeenCalledWith("ApprovalDetail", { coreId: "c", approvalId: "a-1" });
  });

  async function setup(allow: boolean) {
    let resolves = 0;
    const client = fakeClient({
      "approvals.get": { approval: approval() },
      "approvals.resolve": (p: Record<string, unknown>) => {
        resolves += 1;
        if (!p.stepUp) throw stepUpRequired("chal");
        return { approval: approval({ status: "Approved" }) };
      },
    });
    const { core, deps } = makeDeps(client);
    await core.store.put({ id: "c", coreId: "c", deviceId: "dev-1", gatewayUrl: "g", corePubKey: "k", deviceName: "n", pairedAt: 1 });
    await core.stepUpKeys.create("c");
    core.o.gate.allow = allow;
    await renderScreen(ApprovalDetailScreen, { params: { coreId: "c", approvalId: "a-1" } }, deps);
    await fireEvent.press(await screen.findByTestId("approval-approve"));
    return { client, core, resolves: () => resolves };
  }

  it("approve with biometric step-up retries once with the assertion", async () => {
    const { client, core, resolves } = await setup(true);
    await waitFor(() => expect(resolves()).toBe(2));
    expect(core.o.gate.prompts).toBe(1);
    const second = client.calls.filter((c) => c.method === "approvals.resolve")[1];
    expect(second?.params.stepUp).toBeTruthy();
    expect(await screen.findByText("Approved")).toBeTruthy();
  });

  it("biometric denied → no retry, approval stays pending", async () => {
    const { core, resolves } = await setup(false);
    expect(await screen.findByTestId("approval-error")).toHaveTextContent(/Biometric confirmation cancelled/);
    expect(resolves()).toBe(1);
    expect(core.o.gate.prompts).toBe(1);
    expect(screen.getByText("Pending")).toBeTruthy();
    expect(screen.getByTestId("approval-approve")).toBeTruthy();
  });
});

describe("Pairing", () => {
  const offer = JSON.stringify({ gatewayUrl: "http://gw", coreId: "core-1", pairingId: "p", code: "ABCD2345" });

  async function start() {
    const { core, deps } = makeDeps(null);
    const session = { coreId: "core-1", sas: "123456", waitForApproval: jest.fn() };
    const pair = jest.spyOn(core, "pair").mockResolvedValue(session);
    const complete = jest
      .spyOn(core, "completePairing")
      .mockResolvedValue({ record: { id: "core-1", coreId: "core-1" } as never, stepUpRegistered: true });
    const r = await renderScreen(PairingScreen, {}, deps);
    await fireEvent.changeText(screen.getByTestId("pairing-input"), `orkestr://pair?offer=${encodeURIComponent(offer)}`);
    await fireEvent.press(screen.getByTestId("pairing-submit"));
    return { pair, complete, navigation: r.navigation };
  }

  it("shows the SAS and completes only after the user confirms it", async () => {
    const { pair, complete, navigation } = await start();
    expect(await screen.findByTestId("pairing-sas")).toHaveTextContent("123 456");
    expect(pair).toHaveBeenCalledWith(expect.objectContaining({ coreId: "core-1", pairingId: "p" }));
    expect(complete).not.toHaveBeenCalled();
    await fireEvent.press(screen.getByTestId("pairing-sas-confirm"));
    await waitFor(() => expect(complete).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(navigation.reset).toHaveBeenCalled());
  });

  it("a QR seen on many camera frames claims the single-use offer once", async () => {
    const { core, deps } = makeDeps(null);
    const pair = jest.spyOn(core, "pair").mockResolvedValue({ coreId: "core-1", sas: "123456", waitForApproval: jest.fn() });
    await renderScreen(PairingScreen, {}, deps);
    await fireEvent.press(screen.getByTestId("pairing-scan"));
    const link = `orkestr://pair?offer=${encodeURIComponent(offer)}`;
    await act(async () => {
      mockScan?.({ data: link });
      mockScan?.({ data: link });
    });
    expect(await screen.findByTestId("pairing-sas")).toHaveTextContent("123 456");
    await act(async () => mockScan?.({ data: link }));
    expect(pair).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("pairing-sas")).toBeTruthy();
  });

  it("SAS mismatch aborts the pairing", async () => {
    const { complete } = await start();
    await fireEvent.press(await screen.findByTestId("pairing-sas-mismatch"));
    expect(complete).not.toHaveBeenCalled();
    expect(await screen.findByTestId("pairing-error")).toHaveTextContent(/Codes did not match/);
  });

  it("rejects input that is not an offer", async () => {
    const { core, deps } = makeDeps(null);
    const pair = jest.spyOn(core, "pair");
    await renderScreen(PairingScreen, {}, deps);
    await fireEvent.changeText(screen.getByTestId("pairing-input"), "hello");
    await fireEvent.press(screen.getByTestId("pairing-submit"));
    expect(await screen.findByTestId("pairing-error")).toHaveTextContent(/not a pairing code/);
    expect(pair).not.toHaveBeenCalled();
  });

  it("shows the localized error; the raw error only behind 'details'", async () => {
    const { core, deps } = makeDeps(null);
    jest.spyOn(core, "pair").mockRejectedValue(Object.assign(new Error("TypeError: Network request failed (raw)"), { code: "unavailable" }));
    await renderScreen(PairingScreen, {}, deps);
    await fireEvent.changeText(screen.getByTestId("pairing-input"), `orkestr://pair?offer=${encodeURIComponent(offer)}`);
    await fireEvent.press(screen.getByTestId("pairing-submit"));
    const err = await screen.findByTestId("pairing-error");
    expect(err).not.toHaveTextContent(/raw/);
    expect(screen.queryByTestId("pairing-error-detail")).toBeNull();
    await fireEvent.press(screen.getByTestId("pairing-error-toggle"));
    expect(await screen.findByTestId("pairing-error-detail")).toHaveTextContent(/raw/);
  });
});

describe("Settings unpair", () => {
  async function unpairAs(role: string) {
    const client = fakeClient({});
    const { core, deps } = makeDeps(client);
    await core.store.put({ id: "c", coreId: "c", deviceId: "dev-1", gatewayUrl: "g", corePubKey: "k", deviceName: "n", pairedAt: 1, role });
    const unpair = jest.spyOn(core, "unpair").mockResolvedValue(role === "admin" ? { revoked: true } : { revoked: false, reason: "not_admin" });
    const { navigation } = await renderScreen(SettingsScreen, { params: { coreId: "c" } }, deps);
    await fireEvent.press(await screen.findByTestId("settings-unpair"));
    await fireEvent.press(await screen.findByTestId("unpair-confirm-confirm"));
    await waitFor(() => expect(unpair).toHaveBeenCalledWith("c", { revoke: true }));
    return navigation;
  }

  it("admin phone revokes itself and returns to the cores list", async () => {
    const navigation = await unpairAs("admin");
    await waitFor(() => expect(navigation.reset).toHaveBeenCalled());
  });

  it("other roles: explains that the computer must revoke the phone", async () => {
    const navigation = await unpairAs("operator");
    expect(await screen.findByTestId("unpair-note")).toHaveTextContent(/revoke it there/);
    expect(navigation.reset).not.toHaveBeenCalled();
  });
});

describe("notification tap", () => {
  it("routes an approval notification to the approval detail", () => {
    const nav = { navigate: jest.fn() };
    handleNotificationTap(nav, { kind: "approval", coreId: "core-1", approvalId: "a-9" });
    expect(nav.navigate).toHaveBeenCalledWith("ApprovalDetail", { coreId: "core-1", approvalId: "a-9" });
    handleNotificationTap(nav, { category: "taskCompleted" });
    expect(nav.navigate).toHaveBeenLastCalledWith("Cores");
  });
});

describe("disabled modules (Orkestr 2.0)", () => {
  const disabled = (module?: string) => new OrkestrError("module_disabled", "module is disabled", module === undefined ? null : { module });

  it("keeps the module id in the error code and names the module (en / ru)", async () => {
    expect(moduleDisabledCode(disabled("voice"))).toBe("module_disabled:voice");
    expect(moduleDisabledCode(disabled())).toBe("module_disabled");
    expect(moduleDisabledCode(new OrkestrError("forbidden", "no"))).toBeNull();
    const t = i18n.t.bind(i18n);
    expect(errorText(t, "module_disabled:voice")).toBe("Module “Voice and Jarvis” is disabled on the computer. Enable it in Orkestr: Settings → Modules.");
    expect(errorText(t, "module_disabled:acme.tools")).toMatch(/^Module “acme.tools” is disabled/);
    expect(errorText(t, "module_disabled")).toMatch(/^A module this needs is disabled/);
    expect(errorText(t, "timeout")).toBe("The computer did not answer in time.");
    await i18n.changeLanguage("ru");
    try {
      expect(errorText(i18n.t.bind(i18n), "module_disabled:voice")).toBe("Модуль «Голос и Джарвис» выключен на компьютере. Включите его в Orkestr: Настройки → Модули.");
    } finally {
      await i18n.changeLanguage("en");
    }
  });

  it("a screen whose data comes from a disabled module says so instead of a generic error", async () => {
    const client = fakeClient({
      "approvals.list": () => {
        throw disabled("monitor");
      },
    });
    const { deps } = makeDeps(client);
    await renderScreen(ApprovalsScreen, { params: { coreId: "c" } }, deps);
    expect(await screen.findByText("Module “Monitoring” is disabled on the computer. Enable it in Orkestr: Settings → Modules.")).toBeTruthy();
  });

  it("the overview names the disabled module of a failing section", async () => {
    const client = fakeClient({
      ...monitoringFakes,
      "dashboard.snapshot": () => {
        throw disabled("dashboards");
      },
    });
    const { deps } = makeDeps(client);
    await renderScreen(HomeScreen, { params: { coreId: "core-1" } }, deps);
    expect(await screen.findByText("Module “Dashboards” is disabled on the computer. Enable it in Orkestr: Settings → Modules.", {}, { timeout: 5000 })).toBeTruthy();
  });
});
