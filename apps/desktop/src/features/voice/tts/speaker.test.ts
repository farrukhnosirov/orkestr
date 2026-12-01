/**
 * `stopSpeaking()` settles the utterance in flight (core engines play
 * through an `<audio>` element: pausing it fires neither `ended` nor
 * `error`, so `speak()` used to hang and `speaking` stayed on).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => {
  const synth = { release: null as null | ((r: { audioBase64: string; mimeType: string }) => void) };
  const call = vi.fn(
    () =>
      new Promise<{ audioBase64: string; mimeType: string }>((resolve) => {
        synth.release = resolve;
      }),
  );
  const played: Array<{ paused: boolean }> = [];
  return { synth, call, played };
});

vi.mock("../../../core/client", () => ({ maybeClient: () => ({ call: h.call }) }));
vi.mock("./outputTap", () => ({
  tapAudioElement: async () => undefined,
  speechEnded: () => undefined,
  systemSpeechStarted: () => undefined,
  systemSpeechBoundary: () => undefined,
}));

import { type SpeakOptions, speak, stopSpeaking } from "./speaker";

/** An `<audio>` that plays until paused (never ends by itself). */
class FakeAudio {
  playbackRate = 1;
  paused = false;
  onended: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(_url: string) {
    h.played.push(this);
  }
  play(): Promise<void> {
    return Promise.resolve();
  }
  pause(): void {
    this.paused = true;
  }
}

const PIPER: SpeakOptions = { engine: "Piper", lang: "ru-RU", systemVoice: null, cloudVoice: "alloy", style: null, ratePct: 100, pitchPct: 100 };

beforeEach(() => {
  h.played.length = 0;
  h.synth.release = null;
  vi.stubGlobal("Audio", FakeAudio);
  URL.createObjectURL = vi.fn(() => "blob:tts");
  URL.revokeObjectURL = vi.fn();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("stopSpeaking", () => {
  it("resolves a core-engine utterance that is playing", async () => {
    let done = false;
    const p = speak("Добрый вечер, сэр.", PIPER).then(() => (done = true));
    await vi.waitFor(() => expect(h.synth.release).not.toBeNull());
    h.synth.release?.({ audioBase64: "", mimeType: "audio/wav" });
    await vi.waitFor(() => expect(h.played).toHaveLength(1));
    await Promise.resolve();
    expect(done).toBe(false);
    stopSpeaking();
    await p;
    expect(done).toBe(true);
    expect(h.played[0]?.paused).toBe(true);
  });

  it("resolves an utterance whose synthesis is still on its way", async () => {
    const p = speak("Добрый вечер, сэр.", PIPER);
    await vi.waitFor(() => expect(h.call).toHaveBeenCalled());
    stopSpeaking();
    await p; // does not wait for the (up to 60 s) synthesis call
    h.synth.release?.({ audioBase64: "", mimeType: "audio/wav" });
    await Promise.resolve();
    expect(h.played).toHaveLength(0); // a late result is never played
  });
});
