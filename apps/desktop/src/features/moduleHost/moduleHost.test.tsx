import { BRIDGE_CHANNEL, type HostToModule, type ModuleManifest } from "@orkestr/module-sdk";
import type { Event } from "@orkestr/protocol";
import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createModuleBridge, type ModuleBridgeClient } from "./bridge";
import {
  contributionsToCommands,
  contributionsToPanels,
  contributionsToSettings,
  contributionsToStatusBar,
  moduleContributions,
  parseContributionId,
} from "./contributions";
import { entryOf, moduleFrameUrl } from "./frame";
import { ModuleFrame } from "./ModuleFrame";
import { classifyModuleMethod } from "./policy";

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
    { capability: "backend", reason: "helper" },
    { capability: "rpcRead", scope: "projects.list", reason: "projects" },
    { capability: "rpcWrite", scope: "layouts.*", reason: "layouts" },
    { capability: "events", scope: "TaskCompleted", reason: "tasks" },
  ],
  contributes: {
    panels: [{ id: "main", title: { en: "Hello", ru: "Привет" }, icon: "sparkles" }],
    commands: [
      { id: "open", title: "Open Hello", panel: "main" },
      { id: "greet", title: { en: "Greet", ru: "Поприветствовать" } },
    ],
    settings: [{ id: "general", title: "Hello settings", entry: "settings.html" }],
    statusBar: [{ id: "count", text: "Hi", command: "open", alignment: "left" }],
    voiceCommands: [{ phrases: ["say hello"], command: "greet" }],
    menus: [{ location: "tools", command: "open" }],
  },
  requires: [],
};

function setup(client: Partial<ModuleBridgeClient> = {}, extra: Partial<Parameters<typeof createModuleBridge>[0]> = {}) {
  const sent: HostToModule[] = [];
  const frame = { postMessage: (m: HostToModule) => sent.push(m) } as unknown as Window;
  const calls: Array<{ method: string; params: unknown }> = [];
  const handlers: Array<(e: Event) => void> = [];
  const bridge = createModuleBridge({
    manifest: MANIFEST,
    view: { kind: "panel", id: "main" },
    locale: () => "ru",
    theme: () => ({ theme: { "color-bg": "#000" }, colorScheme: "dark" }),
    target: () => frame,
    client: {
      call:
        client.call ??
        (async (method, params) => {
          calls.push({ method, params });
          // `modules.call` / `modules.invoke` answer `{ result }` (ModuleCallResult).
          const inner = (params as { method?: string } | null)?.method;
          return method.startsWith("modules.") ? { result: { ok: inner } } : { ok: method };
        }),
      subscribe:
        client.subscribe ??
        ((_topics, h) => {
          handlers.push(h);
          return () => handlers.splice(handlers.indexOf(h), 1);
        }),
    },
    ...extra,
  });
  const send = (data: unknown, source: unknown = frame, origin = "null") =>
    bridge.handle({ data, source, origin } as unknown as MessageEvent);
  const msg = (type: string, rest: Record<string, unknown> = {}) => ({ ork: BRIDGE_CHANNEL, type, ...rest });
  return { bridge, sent, calls, handlers, send, msg, frame };
}

const flush = () => new Promise((r) => setTimeout(r, 0));

describe("module bridge", () => {
  afterEach(() => vi.useRealTimers());

  it("sends init with theme and language on ready", () => {
    const { sent, send, msg } = setup();
    send(msg("ready"));
    expect(sent[0]).toEqual({
      ork: BRIDGE_CHANNEL,
      type: "init",
      moduleId: "acme.hello",
      view: { kind: "panel", id: "main" },
      theme: { "color-bg": "#000" },
      colorScheme: "dark",
      locale: "ru",
    });
  });

  it("ignores messages from other windows, other origins and other channels", () => {
    const { sent, calls, send, msg } = setup();
    send(msg("call", { id: "1", method: "projects.list" }), {}); // foreign source
    send(msg("call", { id: "2", method: "projects.list" }), undefined, "http://evil.example"); // wrong origin
    send({ type: "call", id: "3", method: "projects.list" }); // no channel marker
    expect(sent).toHaveLength(0);
    expect(calls).toHaveLength(0);
  });

  it("calls permitted methods and refuses everything else", async () => {
    const { sent, calls, send, msg } = setup();
    send(msg("call", { id: "ok", method: "projects.list", params: {} }));
    send(msg("call", { id: "w", method: "layouts.save", params: {} }));
    send(msg("call", { id: "noperm", method: "projects.get", params: {} }));
    send(msg("call", { id: "write-via-read", method: "projects.update", params: {} }));
    send(msg("call", { id: "area", method: "secrets.list", params: {} }));
    send(msg("call", { id: "self", method: "modules.setEnabled", params: {} }));
    send(msg("call", { id: "priv", method: "projects.create", params: {} }));
    await flush();
    // Allowed calls go to the core as `modules.call` (the authoritative grant check there).
    expect(calls).toEqual([
      { method: "modules.call", params: { moduleId: "acme.hello", method: "projects.list", params: {} } },
      { method: "modules.call", params: { moduleId: "acme.hello", method: "layouts.save", params: {} } },
    ]);
    const byId = Object.fromEntries(sent.map((m) => [(m as { id: string }).id, m]));
    expect(byId["ok"]).toMatchObject({ ok: true, result: { ok: "projects.list" } });
    for (const id of ["noperm", "write-via-read", "area", "self", "priv"]) {
      expect(byId[id]).toMatchObject({ ok: false, error: { code: "forbidden" } });
    }
  });

  it("times out a hung call and frees the slot", async () => {
    vi.useFakeTimers();
    const { sent, send, msg } = setup({ call: () => new Promise(() => {}) }, { timeoutMs: 100, maxInFlight: 1 });
    send(msg("call", { id: "a", method: "projects.list" }));
    send(msg("call", { id: "b", method: "projects.list" }));
    await vi.advanceTimersByTimeAsync(0);
    expect(sent.find((m) => (m as { id: string }).id === "b")).toMatchObject({ ok: false, error: { code: "rateLimited" } });
    await vi.advanceTimersByTimeAsync(150);
    expect(sent.find((m) => (m as { id: string }).id === "a")).toMatchObject({ ok: false, error: { code: "timeout" } });
  });

  it("forwards invoke to the module backend", async () => {
    const { calls, send, msg, sent } = setup();
    send(msg("invoke", { id: "i", method: "greet", params: { name: "Ada" } }));
    send(msg("invoke", { id: "bad", method: "../x y" }));
    await flush();
    expect(calls).toEqual([{ method: "modules.invoke", params: { moduleId: "acme.hello", method: "greet", params: { name: "Ada" } } }]);
    // The page gets the handler's result, unwrapped from `{ result }`.
    expect(sent.find((m) => (m as { id: string }).id === "i")).toMatchObject({ ok: true, result: { ok: "greet" } });
    expect(sent.find((m) => (m as { id: string }).id === "bad")).toMatchObject({ ok: false });
  });

  it("forwards only granted, subscribed events", () => {
    const { sent, handlers, send, msg, bridge } = setup();
    send(msg("subscribe", { id: "s1", kinds: ["AgentOutput"] }));
    expect(sent.at(-1)).toMatchObject({ id: "s1", ok: false, error: { code: "forbidden" } });
    expect(handlers).toHaveLength(0);
    send(msg("subscribe", { id: "s2", kinds: ["TaskCompleted"] }));
    expect(sent.at(-1)).toMatchObject({ id: "s2", ok: true });
    handlers[0]!({ kind: "TaskCompleted", payload: { x: 1 } } as unknown as Event);
    handlers[0]!({ kind: "AgentOutput", payload: {} } as unknown as Event);
    expect(sent.filter((m) => m.type === "event")).toEqual([
      { ork: BRIDGE_CHANNEL, type: "event", subscription: "s2", kind: "TaskCompleted", payload: { x: 1 } },
    ]);
    send(msg("unsubscribe", { id: "s2" }));
    expect(handlers).toHaveLength(0);
    send(msg("subscribe", { id: "s3", kinds: ["TaskCompleted"] }));
    bridge.dispose();
    expect(handlers).toHaveLength(0);
  });

  it("forwards only its own backend's ModuleEmitted events and never ModuleInvoke", () => {
    const { sent, handlers, send, msg } = setup();
    send(msg("subscribe", { id: "inv", kinds: ["ModuleInvoke"] }));
    expect(sent.at(-1)).toMatchObject({ id: "inv", ok: false, error: { code: "forbidden" } });
    send(msg("subscribe", { id: "own", kinds: ["ModuleEmitted"] }));
    expect(sent.at(-1)).toMatchObject({ id: "own", ok: true });
    handlers[0]!({ kind: "ModuleEmitted", payload: { moduleId: "other.mod", name: "x", payload: 1 } } as unknown as Event);
    handlers[0]!({ kind: "ModuleEmitted", payload: { moduleId: "acme.hello", name: "tick", payload: 2 } } as unknown as Event);
    expect(sent.filter((m) => m.type === "event")).toEqual([
      { ork: BRIDGE_CHANNEL, type: "event", subscription: "own", kind: "ModuleEmitted", payload: { moduleId: "acme.hello", name: "tick", payload: 2 } },
    ]);
  });

  it("never forwards app-only module traffic (logs, status bar texts), even with an events: * grant", () => {
    const { sent, send, msg } = setup({}, { manifest: { ...MANIFEST, permissions: [...MANIFEST.permissions, { capability: "events", scope: "*", reason: "all" }] } });
    for (const kind of ["ModuleLog", "ModuleStatusItem", "ModuleInvoke"]) {
      send(msg("subscribe", { id: kind, kinds: [kind] }));
      expect(sent.at(-1)).toMatchObject({ id: kind, ok: false, error: { code: "forbidden" } });
    }
  });

  it("refuses notifications without the permission", () => {
    const onNotify = vi.fn();
    const { sent, send, msg } = setup({}, { onNotify });
    send(msg("notify", { id: "n", title: "Hi" }));
    expect(onNotify).not.toHaveBeenCalled();
    expect(sent.at(-1)).toMatchObject({ id: "n", ok: false, error: { code: "forbidden" } });
  });
});

describe("module method policy", () => {
  it("classifies like the core policy", () => {
    expect(classifyModuleMethod("projects.list")).toBe("read");
    expect(classifyModuleMethod("layouts.save")).toBe("write");
    expect(classifyModuleMethod("vcs.discard")).toBe("denied");
    expect(classifyModuleMethod("secrets.get")).toBe("denied");
    expect(classifyModuleMethod("computer.click")).toBe("denied");
  });
});

describe("contributions", () => {
  it("maps contribution points to namespaced definitions", () => {
    let lang = "en";
    const panels = contributionsToPanels(MANIFEST, () => lang);
    expect(panels[0]).toMatchObject({ id: "module:acme.hello/main", moduleId: "acme.hello", icon: "sparkles" });
    expect(panels[0]!.title).toBe("Hello");
    lang = "ru";
    expect(panels[0]!.title).toBe("Привет");
    const commands = contributionsToCommands(MANIFEST, () => "en");
    expect(commands.map((c) => [c.id, c.openPanel, c.invoke])).toEqual([
      ["module:acme.hello/open", "module:acme.hello/main", null],
      ["module:acme.hello/greet", null, "command:greet"],
    ]);
    expect(contributionsToSettings(MANIFEST, () => "en")[0]).toMatchObject({ view: { kind: "settings", id: "general" } });
    expect(contributionsToStatusBar(MANIFEST, () => "en")[0]).toMatchObject({ command: "module:acme.hello/open", alignment: "left", tooltip: null });
    const all = moduleContributions(MANIFEST, () => "en");
    expect(all.voiceCommands[0]).toEqual({ moduleId: "acme.hello", phrases: ["say hello"], command: "module:acme.hello/greet" });
    expect(all.menus[0]).toEqual({ moduleId: "acme.hello", location: "tools", command: "module:acme.hello/open" });
    expect(parseContributionId("module:acme.hello/main")).toEqual({ moduleId: "acme.hello", id: "main" });
    expect(parseContributionId("tasks")).toBeNull();
  });

  it("resolves entries and URLs", () => {
    expect(entryOf(MANIFEST, { kind: "panel", id: "main" })).toBe("index.html");
    expect(entryOf(MANIFEST, { kind: "settings", id: "general" })).toBe("settings.html");
    expect(entryOf(MANIFEST, { kind: "panel", id: "nope" })).toBeNull();
    expect(moduleFrameUrl("acme.hello", "pages/a b.html", true)).toBe("http://orkestr-module.localhost/acme.hello/pages/a%20b.html");
    expect(moduleFrameUrl("acme.hello", "index.html", false)).toBe("orkestr-module://localhost/acme.hello/index.html");
  });
});

describe("ModuleFrame", () => {
  afterEach(cleanup);

  it("renders a sandboxed iframe without same-origin", () => {
    const client: ModuleBridgeClient = { call: async () => null, subscribe: () => () => {} };
    const { container } = render(
      <ModuleFrame manifest={MANIFEST} view={{ kind: "panel", id: "main" }} client={client} urlFor={(id, e) => `about:blank#${id}/${e}`} />,
    );
    const frame = container.querySelector("iframe")!;
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    expect(frame.getAttribute("sandbox")).not.toContain("allow-same-origin");
    expect(frame.getAttribute("src")).toBe("about:blank#acme.hello/index.html");
    expect(frame.getAttribute("referrerpolicy")).toBe("no-referrer");
  });

  it("shows an error for a view without a page", () => {
    const { getByRole } = render(<ModuleFrame manifest={MANIFEST} view={{ kind: "settings", id: "nope" }} urlFor={() => "about:blank"} />);
    expect(getByRole("alert").textContent).toContain("Hello");
  });
});
