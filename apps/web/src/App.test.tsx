import { type DeviceRecord, MemoryKeyStore, OrkestrError, type PairingSession } from "@orkestr/client";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { I18nextProvider } from "react-i18next";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { type AppDeps, DepsProvider } from "./deps";
import type { AuthState, GatewayApi } from "./gateway";
import { buildResources, i18n } from "./i18n";
import { EditorPanel } from "./panels/EditorPanel";
import { ApprovalsPanel } from "./panels/lists";
import { SettingsPanel } from "./panels/SettingsPanel";
import { TerminalPanel } from "./panels/TerminalPanel";
import { type RemoteClient, callWithStepUp } from "./remote";
import { Pairing } from "./screens/Pairing";

type Handler = (params: Record<string, unknown>) => unknown;

function fakeClient(handlers: Record<string, Handler>) {
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const client = {
    call: vi.fn(async (method: string, params: Record<string, unknown>) => {
      calls.push({ method, params });
      const h = handlers[method];
      if (!h) throw new OrkestrError("not_found", method);
      return h(params);
    }),
    subscribe: vi.fn(() => () => {}),
    close: vi.fn(),
  } as unknown as RemoteClient;
  return { client, calls };
}

function fakeGateway(state: Partial<AuthState> = {}): GatewayApi {
  return {
    url: "http://gw",
    state: vi.fn(async () => ({ hasAccount: true, authenticated: false, totpEnabled: true, ...state })),
    registerPasskey: vi.fn(async () => ({ token: "t" })),
    loginPasskey: vi.fn(async () => ({ token: "t" })),
    totpLogin: vi.fn(async (code: string) => {
      if (code !== "123456") throw Object.assign(new Error("bad"), { status: 401 });
      return { token: "t" };
    }),
    logout: vi.fn(async () => {}),
    vapidKey: vi.fn(async () => null),
    enrollmentToken: vi.fn(async () => ({ token: "enroll-123", expiresAt: "2026-10-22T10:00:00Z" })),
  };
}

const device = {
  id: "core-1",
  gatewayUrl: "http://gw",
  coreId: "core-1",
  deviceId: "dev-1",
  corePubKey: "x",
  role: "operator",
  deviceName: "Browser",
  keyPair: {} as CryptoKeyPair,
  pairedAt: 1,
} satisfies DeviceRecord;

function deps(over: Partial<AppDeps> = {}): AppDeps {
  return {
    gateway: fakeGateway(),
    store: new MemoryKeyStore(),
    connect: vi.fn(async () => fakeClient({ "projects.list": () => ({ projects: [] }) }).client),
    pair: vi.fn(),
    stepUp: vi.fn(async () => ({ credentialId: "c", authenticatorData: "a", clientDataJSON: "d", signature: "s" })),
    registerStepUp: vi.fn(async () => ({})),
    ...over,
  };
}

function renderWith(d: AppDeps, ui: ReactNode) {
  return render(
    <I18nextProvider i18n={i18n}>
      <DepsProvider deps={d}>{ui}</DepsProvider>
    </I18nextProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("en");
});
afterEach(cleanup);

describe("locales", () => {
  it("ship en and ru with the same keys (deep)", () => {
    const res = buildResources();
    const keys = (o: unknown, p = ""): string[] =>
      typeof o === "object" && o !== null
        ? Object.entries(o).flatMap(([k, v]) => keys(v, `${p}${k}.`))
        : [p.replace(/_(one|few|many|other)\.$/, ".")];
    const en = new Set(keys(res.en?.common));
    const ru = new Set(keys(res.ru?.common));
    expect([...en].filter((k) => !ru.has(k))).toEqual([]);
    expect([...ru].filter((k) => !en.has(k))).toEqual([]);
  });
});

describe("login", () => {
  it("rejects a wrong TOTP code and continues to pairing on success", async () => {
    const d = deps();
    renderWith(d, <App />);
    const code = await screen.findByLabelText("Authenticator code");
    fireEvent.change(code, { target: { value: "000000" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in with code" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/rejected/);
    fireEvent.change(code, { target: { value: "123456" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in with code" }));
    expect(await screen.findByText("Pair this browser")).toBeTruthy();
  });

  it("offers passkey registration on a fresh gateway", async () => {
    const d = deps({ gateway: fakeGateway({ hasAccount: false }) });
    renderWith(d, <App />);
    fireEvent.click(await screen.findByRole("button", { name: "Create account with a passkey" }));
    await waitFor(() => expect(d.gateway.registerPasskey).toHaveBeenCalledWith("owner"));
  });

  it("goes straight to the workspace for a paired, signed-in device", async () => {
    const store = new MemoryKeyStore();
    await store.put(device);
    const d = deps({ store, gateway: fakeGateway({ authenticated: true }) });
    renderWith(d, <App />);
    expect(await screen.findByText("No projects yet.")).toBeTruthy();
    expect(d.connect).toHaveBeenCalledWith(device, undefined, expect.anything());
  });
});

describe("pairing", () => {
  it("shows the SAS and finishes when the desktop approves", async () => {
    let approve: (r: DeviceRecord) => void = () => {};
    const session: PairingSession = {
      coreId: "core-1",
      sas: "482913",
      waitForApproval: () => new Promise((r) => (approve = r)),
    };
    const pair = vi.fn(async () => session);
    const onPaired = vi.fn();
    renderWith(deps({ pair }), <Pairing onPaired={onPaired} />);
    fireEvent.change(screen.getByLabelText("Pairing text (orkestr-pair:…)"), {
      target: { value: 'orkestr-pair:{"gatewayUrl":"http://gw","coreId":"core-1","pairingId":"p1","code":"ABCD1234"}' },
    });
    fireEvent.click(screen.getByRole("button", { name: "Pair" }));
    expect((await screen.findByLabelText("Verification code")).textContent).toBe("482 913");
    expect(pair).toHaveBeenCalledWith(expect.objectContaining({ pairingId: "p1", code: "ABCD1234", coreId: "core-1" }));
    await act(async () => approve(device));
    expect(onPaired).toHaveBeenCalledWith(device);
  });

  it("creates a one-time enrollment token for connecting a computer", async () => {
    const d = deps();
    renderWith(d, <Pairing onPaired={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Create enrollment token" }));
    expect((await screen.findByLabelText("Enrollment token")).textContent).toBe("enroll-123");
    expect(d.gateway.enrollmentToken).toHaveBeenCalledOnce();
  });

  it("rejects text that is not a pairing payload", async () => {
    renderWith(deps(), <Pairing onPaired={() => {}} />);
    fireEvent.change(screen.getByLabelText("Pairing text (orkestr-pair:…)"), { target: { value: "hello" } });
    fireEvent.click(screen.getByRole("button", { name: "Pair" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/not a valid/);
  });
});

describe("approvals with step-up", () => {
  it("retries approvals.resolve with an assertion after forbidden{stepUpRequired}", async () => {
    let resolved = 0;
    const { client, calls } = fakeClient({
      "approvals.list": () => ({
        approvals: resolved
          ? []
          : [{ id: "a1", risk: "High", actionSummary: "git push --force", capability: "Git", status: "Pending" }],
      }),
      "approvals.resolve": (p) => {
        if (!p.stepUp) throw new OrkestrError("forbidden", "step-up", { stepUpRequired: true, challenge: "Y2hhbA" });
        resolved++;
        return { approval: {} };
      },
    });
    const d = deps();
    renderWith(d, <ApprovalsPanel client={client} />);
    fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
    expect(await screen.findByText("Nothing is waiting for your approval.")).toBeTruthy();
    expect(d.stepUp).toHaveBeenCalledWith("Y2hhbA");
    const resolves = calls.filter((c) => c.method === "approvals.resolve");
    expect(resolves).toHaveLength(2);
    expect(resolves[1]?.params).toMatchObject({ approvalId: "a1", decision: "Approve", stepUp: { clientDataJSON: "d" } });
  });

  it("does not retry on other errors", async () => {
    const { client } = fakeClient({ "approvals.resolve": () => { throw new OrkestrError("forbidden", "no role"); } });
    const stepUp = vi.fn();
    await expect(
      callWithStepUp(client, "approvals.resolve", { approvalId: "a", decision: "Reject" }, stepUp),
    ).rejects.toMatchObject({ code: "forbidden" });
    expect(stepUp).not.toHaveBeenCalled();
  });
});

describe("terminal and editor", () => {
  it("shows 'remote terminal disabled' on forbidden", async () => {
    const { client } = fakeClient({ "terminal.open": () => { throw new OrkestrError("forbidden", "remote terminal is not enabled"); } });
    renderWith(deps(), <TerminalPanel client={client} projectId="p1" />);
    fireEvent.click(screen.getByRole("button", { name: "Open terminal" }));
    expect(await screen.findByText("Remote terminal disabled")).toBeTruthy();
  });

  it("reads and saves a file with the expected hash", async () => {
    const { client, calls } = fakeClient({
      "files.read": () => ({ path: "README.md", content: "hello", binary: false, hash: "h1", readonly: false }),
      "files.write": () => ({ hash: "h2" }),
    });
    renderWith(deps(), <EditorPanel client={client} projectId="p1" />);
    fireEvent.change(screen.getByLabelText("File path in the project"), { target: { value: "README.md" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    const area = await screen.findByLabelText("File content");
    expect((area as HTMLTextAreaElement).value).toBe("hello");
    fireEvent.change(area, { target: { value: "hello orkestr-p4" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Saved.")).toBeTruthy();
    expect(calls.find((c) => c.method === "files.write")?.params).toEqual({
      projectId: "p1",
      path: "README.md",
      content: "hello orkestr-p4",
      expectedHash: "h1",
    });
  });

  it("asks before opening another file over unsaved edits", async () => {
    const { client, calls } = fakeClient({
      "files.read": (p) => ({ path: p.path, content: `text of ${String(p.path)}`, binary: false, hash: "h", readonly: false }),
    });
    renderWith(deps(), <EditorPanel client={client} projectId="p1" />);
    const path = screen.getByLabelText("File path in the project");
    fireEvent.change(path, { target: { value: "a.txt" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    const area = await screen.findByLabelText("File content");
    fireEvent.change(area, { target: { value: "edited" } });
    fireEvent.change(path, { target: { value: "b.txt" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/a\.txt has unsaved changes/);
    expect(calls.filter((c) => c.method === "files.read")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect((screen.getByLabelText("File content") as HTMLTextAreaElement).value).toBe("edited");
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.click(await screen.findByRole("button", { name: "Discard and open" }));
    await waitFor(() => expect((screen.getByLabelText("File content") as HTMLTextAreaElement).value).toBe("text of b.txt"));
  });
});

/** Fake client whose connection state the test drives. */
function liveClient(handlers: Record<string, Handler>) {
  const f = fakeClient(handlers);
  let listener: (s: string, e?: { code: string; message: string }) => void = () => {};
  (f.client as { onStateChange?: unknown }).onStateChange = (l: typeof listener) => {
    listener = l;
    l("open");
    return () => {};
  };
  return { ...f, setState: (s: string, e?: { code: string; message: string }) => act(() => listener(s, e)) };
}

async function signedInWorkspace(client: RemoteClient, over: Partial<AppDeps> = {}) {
  const store = new MemoryKeyStore();
  await store.put(device);
  const d = deps({ store, gateway: fakeGateway({ authenticated: true }), connect: vi.fn(async () => client), ...over });
  renderWith(d, <App />);
  return d;
}

describe("workspace", () => {
  it("keeps unsaved editor text and the terminal session across tab switches", async () => {
    const { client, calls } = fakeClient({
      "projects.list": () => ({ projects: [{ id: "p1", name: "Backend" }] }),
      "tasks.list": () => ({ tasks: [] }),
      "files.read": () => ({ path: "a.txt", content: "one", binary: false, hash: "h", readonly: false }),
    });
    await signedInWorkspace(client);
    fireEvent.click(await screen.findByRole("button", { name: "Backend" }));
    fireEvent.click(screen.getByRole("tab", { name: "Editor" }));
    fireEvent.change(screen.getByLabelText("File path in the project"), { target: { value: "a.txt" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(await screen.findByLabelText("File content"), { target: { value: "draft" } });
    fireEvent.click(screen.getByRole("tab", { name: "Projects" }));
    fireEvent.click(screen.getByRole("tab", { name: "Editor" }));
    expect((screen.getByLabelText("File content") as HTMLTextAreaElement).value).toBe("draft");
    expect(calls.some((c) => c.method === "terminal.close")).toBe(false);
  });

  it("shows a retry for a failed project list", async () => {
    let fail = true;
    const { client } = fakeClient({
      "projects.list": () => {
        if (fail) throw new OrkestrError("timeout", "slow");
        return { projects: [{ id: "p1", name: "Backend" }] };
      },
    });
    await signedInWorkspace(client);
    expect((await screen.findByRole("alert")).textContent).toBe("Timed out.");
    fail = false;
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("button", { name: "Backend" })).toBeTruthy();
  });

  it("reloads approvals when a new request arrives", async () => {
    let pending: unknown[] = [];
    let emit: (ev: unknown) => void = () => {};
    const { client } = fakeClient({ "approvals.list": () => ({ approvals: pending }) });
    (client.subscribe as unknown as ReturnType<typeof vi.fn>).mockImplementation((_t: string[], h: (ev: unknown) => void) => {
      emit = h;
      return () => {};
    });
    renderWith(deps(), <ApprovalsPanel client={client} />);
    expect(await screen.findByText("Nothing is waiting for your approval.")).toBeTruthy();
    pending = [{ id: "a2", risk: "Low", actionSummary: "npm install", capability: "Shell", status: "Pending" }];
    act(() => emit({ kind: "ApprovalRequested", payload: {} }));
    expect(await screen.findByText("npm install")).toBeTruthy();
  });

  it("shows reconnecting, then sends a revoked device to re-pairing with confirmation", async () => {
    const live = liveClient({ "projects.list": () => ({ projects: [] }) });
    let hooks: { onHandshakeError?: (c: string) => void } = {};
    const d = await signedInWorkspace(live.client, {
      connect: vi.fn(async (_r: DeviceRecord, _t?: string, h?: typeof hooks) => {
        hooks = h ?? {};
        return live.client;
      }),
    });
    await screen.findByText("No projects yet.");
    live.setState("reconnecting");
    expect((await screen.findByRole("status")).textContent).toMatch(/Reconnecting/);
    live.setState("open");
    await waitFor(() => expect(screen.queryByText(/Reconnecting/)).toBeNull());
    hooks.onHandshakeError?.("revoked");
    live.setState("closed", { code: "unauthorized", message: "refused" });
    expect((await screen.findByRole("alert")).textContent).toBe("Your core revoked this browser.");
    expect(live.client.close).toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Pair again" }));
    expect(await d.store.list()).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    expect(await screen.findByText("Pair this browser")).toBeTruthy();
    expect(await d.store.list()).toHaveLength(0);
  });

  it("does not spin forever when the key store is unavailable", async () => {
    const store = new MemoryKeyStore();
    vi.spyOn(store, "list").mockRejectedValue(new Error("IndexedDB blocked"));
    renderWith(deps({ store, gateway: fakeGateway({ authenticated: true }) }), <App />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/cannot keep the device key/);
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
  });

  it("offers Retry when the gateway is unreachable", async () => {
    const gateway = fakeGateway();
    (gateway.state as ReturnType<typeof vi.fn>).mockRejectedValueOnce(new Error("offline"));
    renderWith(deps({ gateway }), <App />);
    expect((await screen.findByRole("alert")).textContent).toBe("The Orkestr gateway is not reachable.");
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByLabelText("Authenticator code")).toBeTruthy();
  });
});

describe("settings: forget device", () => {
  it("asks first; an admin browser revokes itself on the core before deleting the key", async () => {
    const { client, calls } = fakeClient({ "devices.revoke": () => ({}) });
    const onForget = vi.fn();
    renderWith(deps(), <SettingsPanel client={client} device={{ ...device, role: "admin" }} onForget={onForget} />);
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    expect(onForget).not.toHaveBeenCalled();
    expect(screen.getByText(/revokes itself on the core/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    await waitFor(() => expect(onForget).toHaveBeenCalledOnce());
    expect(calls.find((c) => c.method === "devices.revoke")?.params).toEqual({ deviceId: "dev-1" });
  });

  it("keeps the key when the core refuses the revocation", async () => {
    const { client } = fakeClient({ "devices.revoke": () => { throw new OrkestrError("forbidden", "no"); } });
    const onForget = vi.fn();
    renderWith(deps(), <SettingsPanel client={client} device={{ ...device, role: "admin" }} onForget={onForget} />);
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    expect(await screen.findByText(/did not revoke this browser: Not allowed/)).toBeTruthy();
    expect(onForget).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Delete the key on this browser only" }));
    expect(onForget).toHaveBeenCalledOnce();
  });

  it("a non-admin browser only deletes its key, after confirmation", async () => {
    const { client, calls } = fakeClient({});
    const onForget = vi.fn();
    renderWith(deps(), <SettingsPanel client={client} device={device} onForget={onForget} />);
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    expect(screen.getByText(/also revoke it on the desktop/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Forget this device" }));
    expect(onForget).toHaveBeenCalledOnce();
    expect(calls.some((c) => c.method === "devices.revoke")).toBe(false);
  });
});

describe("modules (Orkestr 2.0)", () => {
  const info = (id: string, enabled: boolean, areas: string[]) => ({
    id,
    kind: "builtin",
    enabled,
    state: enabled ? "running" : "disabled",
    requires: [],
    requiredBy: [],
    areas,
    version: "2.0.0",
    name: null,
    description: null,
    error: null,
  });

  it("hides tabs and Web Push of disabled modules and follows ModulesChanged", async () => {
    let emit: (ev: unknown) => void = () => {};
    const { client } = fakeClient({
      "projects.list": () => ({ projects: [] }),
      // A disabled module owning an area of a tab hides that tab (hypothetical owner of `terminal`).
      "modules.list": () => ({ modules: [info("core", true, ["projects"]), info("shell", false, ["terminal"]), info("remote", false, ["remote", "devices", "push"])] }),
    });
    (client.subscribe as unknown as ReturnType<typeof vi.fn>).mockImplementation((topics: string[], h: (ev: unknown) => void) => {
      if (topics.includes("global")) emit = h;
      return () => {};
    });
    await signedInWorkspace(client);
    await waitFor(() => expect(screen.queryByRole("tab", { name: "Terminal" })).toBeNull());
    expect(screen.getByRole("tab", { name: "Projects" })).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "Device" }));
    expect(screen.queryByRole("switch")).toBeNull();
    act(() => emit({ kind: "ModulesChanged", payload: { modules: [info("shell", true, ["terminal"]), info("remote", true, ["remote", "devices", "push"])] } }));
    expect(await screen.findByRole("tab", { name: "Terminal" })).toBeTruthy();
    expect(screen.getByRole("switch")).toBeTruthy();
  });

  it("shows every tab against an older core without modules.list", async () => {
    const { client } = fakeClient({ "projects.list": () => ({ projects: [] }) });
    await signedInWorkspace(client);
    expect(await screen.findByRole("tab", { name: "Terminal" })).toBeTruthy();
    expect(screen.getAllByRole("tab")).toHaveLength(6);
  });

  it("translates module_disabled with the module's name (en and ru)", async () => {
    const { client } = fakeClient({
      "projects.list": () => {
        throw new OrkestrError("module_disabled", "module codex is disabled", { module: "codex" });
      },
      "approvals.list": () => {
        throw new OrkestrError("module_disabled", "disabled", { module: "voice" });
      },
    });
    await signedInWorkspace(client);
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Module “Codex” is disabled on your computer. Enable it in Orkestr on the desktop: Settings → Modules.",
    );
    cleanup();
    await i18n.changeLanguage("ru");
    try {
      renderWith(deps(), <ApprovalsPanel client={client} />);
      expect((await screen.findByRole("alert")).textContent).toBe(
        "Модуль «Голос и Джарвис» выключен на компьютере. Включите его в Orkestr на компьютере: Настройки → Модули.",
      );
    } finally {
      await i18n.changeLanguage("en");
    }
  });
});
