import type { Event } from "@orkestr/protocol";
import type { WebSocketLike } from "@orkestr/client";
import { afterEach, describe, expect, it, vi } from "vitest";

import { connectModuleBackend, parseInvoke, readModuleEnv } from "./backend";
import { BRIDGE_CHANNEL, parseHostMessage, parseModuleMessage } from "./bridge";
import type { ModulePermission } from "./manifest";
import { eventAllowed, isValidMethodPattern, localized, methodMatches, methodViolation } from "./permissions";
import { connectModuleUi, ModuleBridgeError, type UiEnvironment } from "./ui";

/** A fake parent window + iframe window pair. */
function fakeFrame() {
  const listeners = new Set<(e: MessageEvent) => void>();
  const sent: unknown[] = [];
  const host = { postMessage: (msg: unknown) => sent.push(msg) };
  const style = new Map<string, string>();
  const root = {
    style: { setProperty: (k: string, v: string) => style.set(k, v) },
    dataset: {} as Record<string, string>,
    lang: "",
  } as unknown as HTMLElement;
  const env: UiEnvironment = {
    self: {
      addEventListener: (_: string, l: unknown) => listeners.add(l as (e: MessageEvent) => void),
      removeEventListener: (_: string, l: unknown) => listeners.delete(l as (e: MessageEvent) => void),
    } as UiEnvironment["self"],
    host: host as unknown as UiEnvironment["host"],
    root,
  };
  const deliver = (data: unknown, source: unknown = host) => {
    for (const l of [...listeners]) l({ data, source } as MessageEvent);
  };
  return { env, sent, deliver, style, root, listeners };
}

const init = {
  ork: BRIDGE_CHANNEL,
  type: "init",
  moduleId: "acme.hello",
  view: { kind: "panel", id: "main" },
  theme: { "color-bg": "#111", "bad name": "x" },
  colorScheme: "dark",
  locale: "ru",
};

describe("ui bridge", () => {
  afterEach(() => vi.useRealTimers());

  it("connects on init, applies the theme and answers calls", async () => {
    const f = fakeFrame();
    const connecting = connectModuleUi({ env: f.env });
    expect(f.sent[0]).toEqual({ ork: BRIDGE_CHANNEL, type: "ready" });
    // Messages from another window are ignored.
    f.deliver(init, {});
    f.deliver(init);
    const ui = await connecting;
    expect(ui.moduleId).toBe("acme.hello");
    expect(ui.locale).toBe("ru");
    expect(f.style.get("--ok-color-bg")).toBe("#111");
    expect(f.style.has("--ok-bad name")).toBe(false);
    expect(f.root.lang).toBe("ru");

    const call = ui.call("projects.list", {});
    const req = f.sent[1] as { id: string; method: string };
    expect(req).toMatchObject({ type: "call", method: "projects.list" });
    f.deliver({ ork: BRIDGE_CHANNEL, type: "result", id: req.id, ok: true, result: { projects: [] } });
    await expect(call).resolves.toEqual({ projects: [] });

    const denied = ui.call("secrets.list", {} as never);
    const req2 = f.sent[2] as { id: string };
    f.deliver({ ork: BRIDGE_CHANNEL, type: "result", id: req2.id, ok: false, error: { code: "forbidden", message: "no" } });
    await expect(denied).rejects.toMatchObject({ code: "forbidden" });

    // Theme updates reach listeners.
    const seen: string[] = [];
    ui.onThemeChange((_t, scheme) => seen.push(scheme));
    f.deliver({ ork: BRIDGE_CHANNEL, type: "theme", theme: { "color-bg": "#fff" }, colorScheme: "light" });
    expect(seen).toEqual(["light"]);
    expect(f.style.get("--ok-color-bg")).toBe("#fff");
    ui.dispose();
    expect(f.listeners.size).toBe(0);
  });

  it("times out calls and the initial handshake", async () => {
    vi.useFakeTimers();
    const f = fakeFrame();
    const never = connectModuleUi({ env: f.env, initTimeoutMs: 50 });
    vi.advanceTimersByTime(60);
    await expect(never).rejects.toBeInstanceOf(ModuleBridgeError);

    const g = fakeFrame();
    const connecting = connectModuleUi({ env: g.env, timeoutMs: 100 });
    g.deliver(init);
    const ui = await connecting;
    const call = ui.call("projects.list", {});
    vi.advanceTimersByTime(150);
    await expect(call).rejects.toMatchObject({ code: "timeout" });
  });

  it("routes subscribed events and unsubscribes", async () => {
    const f = fakeFrame();
    const connecting = connectModuleUi({ env: f.env });
    f.deliver(init);
    const ui = await connecting;
    const got: string[] = [];
    const subscribing = ui.subscribe(["TaskCompleted"], (kind) => got.push(kind));
    const req = f.sent[1] as { id: string; type: string };
    expect(req.type).toBe("subscribe");
    f.deliver({ ork: BRIDGE_CHANNEL, type: "result", id: req.id, ok: true, result: null });
    const off = await subscribing;
    f.deliver({ ork: BRIDGE_CHANNEL, type: "event", subscription: req.id, kind: "TaskCompleted", payload: {} });
    f.deliver({ ork: BRIDGE_CHANNEL, type: "event", subscription: "other", kind: "TaskCompleted", payload: {} });
    expect(got).toEqual(["TaskCompleted"]);
    off();
    expect(f.sent.at(-1)).toEqual({ ork: BRIDGE_CHANNEL, type: "unsubscribe", id: req.id });
  });
});

describe("bridge protocol", () => {
  it("parses only well-formed messages", () => {
    expect(parseModuleMessage({ ork: BRIDGE_CHANNEL, type: "call", id: "r1", method: "projects.list" })).toMatchObject({ params: {} });
    expect(parseModuleMessage({ type: "call", id: "r1", method: "projects.list" })).toBeNull();
    expect(parseModuleMessage({ ork: BRIDGE_CHANNEL, type: "call", id: "x".repeat(65), method: "a.b" })).toBeNull();
    expect(parseModuleMessage({ ork: BRIDGE_CHANNEL, type: "subscribe", id: "s", kinds: [1] })).toBeNull();
    expect(parseModuleMessage({ ork: BRIDGE_CHANNEL, type: "notify", id: "n", title: "" })).toBeNull();
    expect(parseModuleMessage({ ork: BRIDGE_CHANNEL, type: "eval", code: "x" })).toBeNull();
    expect(parseHostMessage({ ork: BRIDGE_CHANNEL, type: "result", id: "r", ok: false })).toBeNull();
    expect(parseHostMessage(init)).not.toBeNull();
  });
});

describe("permissions", () => {
  const perms: ModulePermission[] = [
    { capability: "rpcRead", scope: "projects.*", reason: "r" },
    { capability: "rpcWrite", scope: "layouts.save", reason: "r" },
    { capability: "events", scope: "TaskCompleted", reason: "r" },
  ];
  const classify = (m: string) => (m.endsWith(".list") || m.endsWith(".get") ? "read" : m === "vcs.discard" ? "denied" : "write") as "read" | "write" | "denied";

  it("matches patterns and classes like the Rust host", () => {
    expect(isValidMethodPattern("projects.*")).toBe(true);
    expect(isValidMethodPattern("*")).toBe(false);
    expect(isValidMethodPattern("secrets.list")).toBe(false);
    expect(methodMatches("projects.*", "projects.list")).toBe(true);
    expect(methodMatches("projects.*", "projectsx.list")).toBe(false);
    expect(methodViolation(perms, "projects.list", classify)).toBeNull();
    expect(methodViolation(perms, "projects.update", classify)).toMatch(/no permission/);
    expect(methodViolation(perms, "layouts.save", classify)).toBeNull();
    expect(methodViolation(perms, "secrets.list", classify)).toMatch(/not available/);
    expect(methodViolation(perms, "vcs.discard", classify)).toMatch(/not available/);
    expect(methodViolation(perms, "bad", classify)).toMatch(/not a method/);
    expect(eventAllowed(perms, "TaskCompleted")).toBe(true);
    expect(eventAllowed(perms, "AgentOutput")).toBe(false);
    expect(localized({ en: "Hello", ru: "Привет" }, "ru-RU")).toBe("Привет");
    expect(localized({ en: "Hello" }, "de")).toBe("Hello");
  });
});

describe("backend client", () => {
  it("reads the module environment", () => {
    expect(() => readModuleEnv({})).toThrow(/started by Orkestr/);
    expect(readModuleEnv({ ORKESTR_MODULE_URL: "ws://x", ORKESTR_MODULE_TOKEN: "okm_1", ORKESTR_MODULE_ID: "acme.hello" })).toEqual({
      url: "ws://x",
      token: "okm_1",
      moduleId: "acme.hello",
      dataDir: null,
    });
  });

  it("answers invoke events through modules.respond", async () => {
    const frames: Array<Record<string, unknown>> = [];
    let socket: (WebSocketLike & { push(f: unknown): void }) | null = null;
    const factory = (): WebSocketLike => {
      const s = {
        readyState: 0,
        onopen: null as ((ev: unknown) => void) | null,
        onmessage: null as ((ev: { data: unknown }) => void) | null,
        onclose: null as ((ev: { code: number; reason: string }) => void) | null,
        onerror: null,
        send(data: string) {
          const f = JSON.parse(data) as Record<string, unknown>;
          frames.push(f);
          const reply = (result: unknown) => s.push({ type: "res", id: f["id"], ok: true, result });
          if (f["type"] === "auth") reply({ sessionId: "s", serverVersion: "2.0.0", protocolVersion: 1, lastSeq: 0 });
          else if (f["type"] === "sub") reply({ topics: f["topics"] });
          else reply({});
        },
        close() {
          s.readyState = 3;
        },
        push(frame: unknown) {
          queueMicrotask(() => s.onmessage?.({ data: JSON.stringify(frame) }));
        },
      };
      socket = s;
      queueMicrotask(() => {
        s.readyState = 1;
        s.onopen?.({});
      });
      return s;
    };
    const mod = await connectModuleBackend({
      env: { url: "ws://core/rpc", token: "okm_t", moduleId: "acme.hello", dataDir: null },
      client: { webSocket: factory, reconnect: false, replayOnReconnect: false },
    });
    expect(frames[0]).toMatchObject({ type: "auth", token: "okm_t" });
    mod.handle("greet", (p: { name: string }) => `Hello, ${p.name}!`);
    const invoke = (requestId: string, method: string, moduleId = "acme.hello") =>
      socket!.push({
        type: "event",
        seq: 0,
        event: { seq: 0, id: "e", ts: "", projectId: null, taskId: null, agentId: null, nodeId: null, correlationId: null, kind: "ModuleInvoke", payload: { moduleId, requestId, method, params: { name: "Ada" } } },
      });
    invoke("q1", "greet");
    invoke("q2", "missing");
    invoke("q3", "greet", "acme.other");
    await vi.waitFor(() => expect(frames.filter((f) => f["method"] === "modules.respond")).toHaveLength(2));
    const responses = frames.filter((f) => f["method"] === "modules.respond").map((f) => f["params"]);
    expect(responses).toContainEqual({ requestId: "q1", result: "Hello, Ada!" });
    expect(responses).toContainEqual({ requestId: "q2", error: { code: "not_found", message: 'no handler for "missing"' } });
    mod.close();
  });

  it("ignores other events", () => {
    const ev = { kind: "Log", payload: {} } as unknown as Event;
    expect(parseInvoke(ev, "acme.hello")).toBeNull();
  });
});
