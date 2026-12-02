// Restart of a separately running core (`system.restart`, Orkestr 2.1): the
// client asks, watches its connection drop and come back, and checks that a
// new core session answers.
import { type ConnectionState, OrkestrError, type OrkestrClient } from "@orkestr/client";
import { describe, expect, it, vi } from "vitest";

import { restartExternalCore, type CoreRestartPhase } from "./coreRestart";

type Listener = (state: ConnectionState, error?: OrkestrError) => void;

/** A client whose connection state the test drives. */
function fakeClient(answer: (method: string, n: number) => unknown) {
  const listeners = new Set<Listener>();
  let state: ConnectionState = "open";
  let infos = 0;
  const calls: string[] = [];
  const client = {
    call: vi.fn(async (method: string) => {
      calls.push(method);
      const r = answer(method, method === "system.info" ? infos++ : 0);
      if (r instanceof Error) throw r;
      return r;
    }),
    onStateChange: (l: Listener) => {
      listeners.add(l);
      l(state);
      return () => listeners.delete(l);
    },
  };
  const setState = (s: ConnectionState, error?: OrkestrError) => {
    state = s;
    for (const l of [...listeners]) l(s, error);
  };
  return { client: client as unknown as OrkestrClient, calls, setState, listeners };
}

const info = (pid: number, startedAt: string) => ({ pid, startedAt });
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("restartExternalCore", () => {
  it("asks the core, waits for the reconnect and checks the new session", async () => {
    const f = fakeClient((m, n) => (m === "system.info" ? (n === 0 ? info(10, "a") : info(11, "b")) : { pid: 10 }));
    const phases: CoreRestartPhase[] = [];
    const done = restartExternalCore(f.client, { onPhase: (p) => phases.push(p) });
    await tick();
    expect(f.calls).toEqual(["system.info", "system.restart"]);
    f.setState("reconnecting");
    f.setState("open");
    await done;
    expect(f.calls).toEqual(["system.info", "system.restart", "system.info"]);
    expect(phases).toEqual(["restarting", "reconnecting", "done"]);
    expect(f.listeners.size).toBe(0);
  });

  it("passes the core's refusal on (a core inside the app cannot restart itself)", async () => {
    const f = fakeClient((m) => (m === "system.restart" ? new OrkestrError("conflict", "restart the app instead") : info(10, "a")));
    await expect(restartExternalCore(f.client)).rejects.toMatchObject({ code: "conflict" });
    expect(f.listeners.size).toBe(0);
  });

  it("fails when the core does not come back in time", async () => {
    vi.useFakeTimers();
    try {
      const f = fakeClient((m) => (m === "system.info" ? info(10, "a") : { pid: 10 }));
      const done = restartExternalCore(f.client, { timeoutMs: 5_000 });
      const failed = expect(done).rejects.toMatchObject({ code: "disconnected" });
      await vi.advanceTimersByTimeAsync(0);
      f.setState("reconnecting");
      await vi.advanceTimersByTimeAsync(5_001);
      await failed;
    } finally {
      vi.useRealTimers();
    }
  });

  it("fails when the connection is closed for good (token rejected)", async () => {
    const f = fakeClient((m) => (m === "system.info" ? info(10, "a") : { pid: 10 }));
    const done = restartExternalCore(f.client);
    await tick();
    f.setState("reconnecting");
    f.setState("closed", new OrkestrError("unauthorized", "the core rejected the token"));
    await expect(done).rejects.toMatchObject({ code: "unauthorized" });
  });

  it("notices a core that answered but kept running", async () => {
    const f = fakeClient((m) => (m === "system.info" ? info(10, "a") : { pid: 10 }));
    const done = restartExternalCore(f.client);
    await tick();
    f.setState("reconnecting");
    f.setState("open");
    await expect(done).rejects.toMatchObject({ code: "internal" });
  });
});
