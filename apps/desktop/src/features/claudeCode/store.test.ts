// Claude Code store: the bypassPermissions confirmation carried to new chats,
// restart with extra folders (checked first, restored on failure), the chat
// list re-read after closing, and settling a chat on an idle status.
import type { ClaudeSessionInfo, Event } from "@orkestr/protocol";
import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: { method: string; params: Record<string, unknown> }[] = [];
const responses = new Map<string, unknown>();
const fakeClient = {
  call: (method: string, params: Record<string, unknown>) => {
    calls.push({ method, params });
    if (!responses.has(method)) return Promise.reject(new Error(`unexpected ${method}`));
    const r = responses.get(method);
    try {
      return Promise.resolve(typeof r === "function" ? (r as (p: Record<string, unknown>) => unknown)(params) : r);
    } catch (e) {
      return Promise.reject(e);
    }
  },
  subscribe: () => () => undefined,
};
vi.mock("../../core/client", () => ({
  getClient: () => fakeClient,
  maybeClient: () => fakeClient,
}));

import { i18n } from "../../i18n";
import { isAbsoluteDir, useClaudeStore } from "./store";

const P = "11111111-1111-4111-8111-111111111111";
const H = "06a417de-ea3e-4314-9648-2072200e551d";
let n = 0;

function info(patch: Partial<ClaudeSessionInfo> = {}): ClaudeSessionInfo {
  return {
    sessionId: `s${++n}`,
    projectId: P,
    cwd: "C:\\work\\app",
    claudeSessionId: H,
    model: null,
    permissionMode: "default",
    bypassAllowed: false,
    state: "idle",
    title: null,
    pid: 1,
    startedAt: "2026-10-08T00:00:00Z",
    error: null,
    ...patch,
  };
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  calls.length = 0;
  responses.clear();
  useClaudeStore.setState({
    sessions: {},
    tabs: {},
    active: {},
    history: {},
    error: null,
    busy: false,
    bypassConfirmed: false,
    prefs: { model: "default", mode: "default", fallbackModel: "", sidebar: true },
  });
  responses.set("claudeCode.sessions", { live: [], history: [], meta: [] });
  responses.set("claudeCode.stop", null);
});

describe("bypassPermissions confirmation", () => {
  it("a confirmed bypass in a chat carries confirmBypass to new chats and resumes", async () => {
    responses.set("claudeCode.start", (p: Record<string, unknown>) => ({ session: info({ permissionMode: p.permissionMode as never }), history: [] }));
    const id = await useClaudeStore.getState().start(P);
    responses.set("claudeCode.setMode", info({ permissionMode: "bypassPermissions" }));
    expect(await useClaudeStore.getState().setMode(id as string, "bypassPermissions", true)).toBe(true);
    await useClaudeStore.getState().start(P, { resume: H });
    expect(calls.filter((c) => c.method === "claudeCode.start").at(-1)?.params).toMatchObject({ permissionMode: "bypassPermissions", confirmBypass: true, resume: H });
  });

  it("the welcome screen keeps the confirmation; an unconfirmed bypass is not taken", async () => {
    useClaudeStore.getState().setPrefs({ mode: "bypassPermissions" });
    expect(useClaudeStore.getState().prefs.mode).toBe("default");
    useClaudeStore.getState().setPrefs({ mode: "bypassPermissions" }, { confirmBypass: true });
    expect(useClaudeStore.getState().prefs.mode).toBe("bypassPermissions");
    responses.set("claudeCode.start", { session: info({ permissionMode: "bypassPermissions" }), history: [] });
    await useClaudeStore.getState().start(P);
    expect(calls.find((c) => c.method === "claudeCode.start")?.params).toMatchObject({ permissionMode: "bypassPermissions", confirmBypass: true });
  });
});

describe("restart with extra folders", () => {
  it("refuses a relative folder before stopping the chat", async () => {
    responses.set("claudeCode.start", { session: info(), history: [] });
    const id = (await useClaudeStore.getState().start(P)) as string;
    calls.length = 0;
    expect(await useClaudeStore.getState().restartWithDirs(P, id, ["shared"])).toBeNull();
    expect(calls.some((c) => c.method === "claudeCode.stop")).toBe(false);
    expect(useClaudeStore.getState().sessions[id]?.error).toContain("full path");
    expect(isAbsoluteDir("C:\\work\\shared")).toBe(true);
    expect(isAbsoluteDir("\\\\server\\share")).toBe(true);
    expect(isAbsoluteDir("../shared")).toBe(false);
  });

  it("brings the chat back with its previous folders when the new start fails", async () => {
    responses.set("claudeCode.start", (p: Record<string, unknown>) => {
      const dirs = (p.addDirs as string[] | undefined) ?? [];
      if (dirs.includes("D:\\missing")) throw new Error("folder not found");
      return { session: info(), history: [] };
    });
    const id = (await useClaudeStore.getState().start(P, { addDirs: ["D:\\lib"] })) as string;
    expect(await useClaudeStore.getState().restartWithDirs(P, id, ["D:\\lib", "D:\\missing"])).toBeNull();
    const st = useClaudeStore.getState();
    const back = st.active[P] as string;
    expect(back).not.toBe(id);
    expect(st.sessions[back]?.addDirs).toEqual(["D:\\lib"]);
    expect(st.sessions[back]?.error).toContain("folder not found");
    expect(calls.filter((c) => c.method === "claudeCode.start").at(-1)?.params).toMatchObject({ resume: H, addDirs: ["D:\\lib"] });
  });
});

describe("chat list and status", () => {
  it("closing a chat re-reads the chat history", async () => {
    responses.set("claudeCode.start", { session: info(), history: [] });
    const id = (await useClaudeStore.getState().start(P)) as string;
    calls.length = 0;
    await useClaudeStore.getState().close(P, id);
    expect(calls.map((c) => c.method)).toContain("claudeCode.sessions");
  });

  it("an idle status after running settles the chat and sends the queued message", async () => {
    responses.set("claudeCode.start", { session: info(), history: [] });
    const id = (await useClaudeStore.getState().start(P)) as string;
    responses.set("claudeCode.send", info({ sessionId: id, state: "running" }));
    await useClaudeStore.getState().send(id, "first");
    await useClaudeStore.getState().send(id, "second");
    expect(useClaudeStore.getState().sessions[id]?.queue).toEqual(["second"]);
    const status = (state: ClaudeSessionInfo["state"]) =>
      useClaudeStore.getState().onEvent({ seq: 0, kind: "ClaudeCodeStatus", payload: { session: info({ sessionId: id, state }) } } as unknown as Event);
    status("running");
    expect(useClaudeStore.getState().sessions[id]?.chat.running).toBe(true);
    // The turn ended but its `result` event never arrived.
    status("idle");
    expect(useClaudeStore.getState().sessions[id]?.queue).toEqual([]);
    expect(calls.filter((c) => c.method === "claudeCode.send").map((c) => c.params.text)).toEqual(["first", "second"]);
  });
});
