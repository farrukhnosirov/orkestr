/**
 * The wake listener must not leave the microphone open when it is paused or
 * disabled while the mic is still opening, and concurrent syncs for the same
 * target must share one start (one segment subscription).
 */
import type { VoiceConfig } from "@orkestr/protocol";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => {
  const state = { resolveOpen: [] as ((m: unknown) => void)[], rejectOpen: [] as ((e: unknown) => void)[], closed: 0, subscribes: 0, dead: null as null | (() => void) };
  const makeMic = () => {
    const m = {
      isClosed: false,
      isDead: false,
      onDead: (cb: () => void) => {
        state.dead = () => {
          m.isDead = true;
          cb();
        };
        return () => undefined;
      },
      analyser: null,
      subscribe: () => {
        state.subscribes += 1;
        return () => undefined;
      },
      close: () => {
        m.isClosed = true;
        state.closed += 1;
      },
      setBudget: () => undefined,
      setSegmenting: () => undefined,
    };
    return m;
  };
  return { state, makeMic };
});

vi.mock("./audio/mic", () => ({
  MicCapture: {
    open: () =>
      new Promise((resolve, reject) => {
        h.state.resolveOpen.push(resolve);
        h.state.rejectOpen.push(reject);
      }),
  },
}));

import { acquireMic, checkVoiceHealth, shutdownVoice, syncWakeListener } from "./controller";
import { useVoiceStore } from "./store";
import { TEMPLATES_KEY } from "./wake/spotter";
import { VOICE_ENGINE_DEFAULTS } from "./testConfig";

const BASE = {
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
  wake: { enabled: true, phrase: "Jarvis", phrases: ["Jarvis"], sensitivity: 50, cpuBudgetPct: 2, pauseOnBatterySaver: false },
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

const OFF: VoiceConfig = { ...BASE, wake: { ...BASE.wake, enabled: false } };

async function micRequested(n = 1): Promise<void> {
  await vi.waitFor(() => expect(h.state.resolveOpen.length).toBeGreaterThanOrEqual(n));
}

describe("wake listener vs. a mic that is still opening", () => {
  beforeEach(() => {
    window.localStorage.setItem(TEMPLATES_KEY, JSON.stringify({ phrase: "Jarvis", samples: [[[1, 2]], [[1, 2]], [[1, 2]]] }));
    h.state.resolveOpen = [];
    h.state.rejectOpen = [];
    h.state.dead = null;
    h.state.closed = 0;
    h.state.subscribes = 0;
    useVoiceStore.setState({ config: BASE, phase: "idle", mic: [], wakeStatus: "off" });
  });
  afterEach(() => {
    shutdownVoice();
    window.localStorage.removeItem(TEMPLATES_KEY);
  });

  it("disabling the wake word during getUserMedia closes the mic once it opens", async () => {
    const a = syncWakeListener();
    await micRequested();
    expect(useVoiceStore.getState().mic).toContain("wake");
    useVoiceStore.setState({ config: OFF });
    await syncWakeListener(); // superseding sync: nothing to stop yet
    h.state.resolveOpen[0]?.(h.makeMic());
    await a;
    expect(useVoiceStore.getState().mic).not.toContain("wake");
    expect(h.state.closed).toBe(1);
    expect(useVoiceStore.getState().wakeStatus).toBe("off");
  });

  it("concurrent syncs for the same target share one start and one segment subscription", async () => {
    const a = syncWakeListener();
    const b = syncWakeListener();
    await micRequested();
    h.state.resolveOpen[0]?.(h.makeMic());
    await Promise.all([a, b]);
    // One level subscription (openMic) + one segment subscription (wake).
    expect(h.state.subscribes).toBe(2);
    expect(useVoiceStore.getState().wakeStatus).toBe("listening");
    expect(useVoiceStore.getState().mic).toEqual(["wake"]);
  });

  it("a restart superseding an in-flight start keeps the mic for the newer listener", async () => {
    const a = syncWakeListener();
    await micRequested();
    useVoiceStore.setState({ config: { ...BASE, wake: { ...BASE.wake, sensitivity: 70 } } });
    const b = syncWakeListener();
    h.state.resolveOpen[0]?.(h.makeMic());
    await Promise.all([a, b]);
    expect(useVoiceStore.getState().mic).toEqual(["wake"]);
    expect(h.state.closed).toBe(0);
    expect(useVoiceStore.getState().wakeStatus).toBe("listening");
    expect(h.state.subscribes).toBe(2);
  });

  it("shutdown while the mic opens does not leave it open", async () => {
    const a = syncWakeListener();
    await micRequested();
    shutdownVoice();
    h.state.resolveOpen[0]?.(h.makeMic());
    await a;
    expect(useVoiceStore.getState().mic).not.toContain("wake");
    expect(h.state.closed).toBe(1);
  });

  // ADR-0056: the listener never dies silently.
  it("watchdog: a start that failed (no microphone) is retried and recovers", async () => {
    const a = syncWakeListener();
    await micRequested();
    h.state.rejectOpen[0]?.(Object.assign(new Error("no device"), { code: "notFound" }));
    await a;
    expect(useVoiceStore.getState().wakeStatus).toBe("error");
    checkVoiceHealth(Date.now() + 1500); // first retry after 1 s of backoff
    await micRequested(2);
    expect(useVoiceStore.getState().wakeStatus).toBe("restarting");
    h.state.resolveOpen[1]?.(h.makeMic());
    await vi.waitFor(() => expect(useVoiceStore.getState().wakeStatus).toBe("listening"));
    expect(useVoiceStore.getState().wakeError).toBeNull();
  });

  it("watchdog: a listener whose audio stalled is restarted on a fresh device", async () => {
    const a = syncWakeListener();
    await micRequested();
    h.state.resolveOpen[0]?.(h.makeMic());
    await a;
    expect(useVoiceStore.getState().wakeStatus).toBe("listening");
    const now = Date.now();
    checkVoiceHealth(now + 2000);
    expect(h.state.resolveOpen).toHaveLength(1); // audio is still fresh
    checkVoiceHealth(now + 8000); // nothing from the worklet for 8 s
    await micRequested(2);
    expect(h.state.closed).toBe(1); // the dead stream was closed
    h.state.resolveOpen[1]?.(h.makeMic());
    await vi.waitFor(() => expect(useVoiceStore.getState().wakeStatus).toBe("listening"));
    expect(useVoiceStore.getState().mic).toEqual(["wake"]);
  });

  it("watchdog: an unplugged microphone (stream ended) restarts the listener at once", async () => {
    const a = syncWakeListener();
    await micRequested();
    h.state.resolveOpen[0]?.(h.makeMic());
    await a;
    h.state.dead?.();
    await micRequested(2);
    h.state.resolveOpen[1]?.(h.makeMic());
    await vi.waitFor(() => expect(useVoiceStore.getState().wakeStatus).toBe("listening"));
  });

  it("a failed shared opening gives back every purpose that joined it (not only the first)", async () => {
    const a = syncWakeListener();
    await micRequested();
    const meter = acquireMic("meter").catch((e: unknown) => e);
    expect(useVoiceStore.getState().mic).toEqual(["wake", "meter"]);
    h.state.rejectOpen[0]?.(Object.assign(new Error("no device"), { code: "notFound" }));
    await a;
    expect(await meter).toBeInstanceOf(Error);
    expect(useVoiceStore.getState().mic).toEqual([]);
  });

  it("another input device chosen while the mic is open: the next user gets a fresh capture", async () => {
    const meter = acquireMic("meter");
    await micRequested();
    h.state.resolveOpen[0]?.(h.makeMic());
    const first = await meter;
    useVoiceStore.setState({ config: { ...OFF, inputDeviceId: "usb-mic" } });
    const again = acquireMic("enroll");
    await micRequested(2);
    expect(h.state.closed).toBe(1); // the capture on the old device was closed
    h.state.resolveOpen[1]?.(h.makeMic());
    const second = await again;
    expect(second.mic).not.toBe(first.mic);
    second.release();
    first.release();
  });
});
