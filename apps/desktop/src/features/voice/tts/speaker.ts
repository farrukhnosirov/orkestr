/**
 * Text-to-speech (§33, ADR-0046): the OS voices through `speechSynthesis`
 * (default, offline) or any core engine through `voice.synthesize` — Piper,
 * Windows OneCore, Silero (offline) or a cloud engine (opt-in, consent is
 * enforced by the core; only text is sent). The core walks the configured
 * per-language default and fallback chain; the system voice is the last
 * resort here. One utterance at a time: `speak()` interrupts the previous
 * one (Settings samples); the assistant's replies and notifications go
 * through the controller's queue (`say()` / `sayWith()`), which speaks them
 * in turn. Voice per agent maps a template's
 * `VoiceProfile` onto the same options.
 */
import type { TtsEngine, VoiceConfig, VoiceProfile } from "@orkestr/protocol";

import { maybeClient } from "../../../core/client";
import { engineFromProvider, ttsIsCloud } from "../engineMeta";
import { fromBase64 } from "../audio/wav";
import { speechEnded, systemSpeechBoundary, systemSpeechStarted, tapAudioElement } from "./outputTap";

export interface SpeakOptions {
  engine: TtsEngine;
  /** BCP-47 tag, e.g. `ru-RU`. */
  lang: string;
  /** System voice name (`speechSynthesis`), or null for the best match. */
  systemVoice: string | null;
  /** OpenAI voice id. */
  cloudVoice: string;
  style: string | null;
  ratePct: number;
  pitchPct: number;
  /** Voice for a core engine other than OpenAI (Piper voice id, Windows voice, …). */
  coreVoice?: string | null;
  /** Ask the core for exactly `engine` (agent voices) instead of its chain. */
  explicitEngine?: boolean;
}

/** UI language → speech locale. */
export function speechLang(configLanguage: string, uiLanguage: string): string {
  const lang = configLanguage === "auto" ? uiLanguage : configLanguage;
  if (lang.includes("-")) return lang;
  if (lang === "ru") return "ru-RU";
  if (lang === "en") return "en-US";
  return lang;
}

export function optionsFromConfig(c: VoiceConfig, uiLanguage: string): SpeakOptions {
  return {
    engine: c.ttsEngine,
    lang: speechLang(c.language, uiLanguage),
    systemVoice: c.systemVoice,
    cloudVoice: c.cloudVoice,
    style: null,
    ratePct: c.ratePct,
    pitchPct: c.pitchPct,
  };
}

/**
 * Options for an agent's voice (template `VoiceProfile`); falls back to the
 * assistant voice for missing fields. Cloud voices are used only when the
 * assistant config has cloud TTS enabled (consent).
 */
export function optionsForProfile(profile: VoiceProfile | null, base: SpeakOptions): SpeakOptions {
  if (!profile) return base;
  const wanted = engineFromProvider(profile.provider) ?? "System";
  // A cloud voice of an agent is used only when that cloud engine is the selected one (consent).
  const engine: TtsEngine = ttsIsCloud(wanted) && wanted !== base.engine ? "System" : wanted;
  const cloud = engine === "OpenAi";
  const core = engine !== "System" && engine !== "OpenAi";
  return {
    engine,
    explicitEngine: engine !== base.engine,
    coreVoice: core && profile.voice ? profile.voice : (base.coreVoice ?? null),
    lang: profile.language && profile.language !== "auto" ? speechLang(profile.language, base.lang) : base.lang,
    systemVoice: !cloud && profile.voice ? profile.voice : base.systemVoice,
    cloudVoice: cloud && profile.voice ? profile.voice : base.cloudVoice,
    style: profile.style,
    ratePct: profile.ratePct ?? base.ratePct,
    pitchPct: profile.pitchPct ?? base.pitchPct,
  };
}

export interface VoiceLike {
  name: string;
  lang: string;
  localService: boolean;
  default: boolean;
}

/** Best system voice: exact name, else same locale (local first), else same language. */
export function pickVoice<V extends VoiceLike>(voices: readonly V[], lang: string, preferred: string | null): V | null {
  if (preferred) {
    const exact = voices.find((v) => v.name === preferred);
    if (exact) return exact;
  }
  const norm = (s: string) => s.toLowerCase().replace("_", "-");
  const want = norm(lang);
  const primary = want.split("-")[0] ?? want;
  const rank = (v: V) => {
    const l = norm(v.lang);
    let r = 0;
    if (l === want) r += 4;
    else if (l.split("-")[0] === primary) r += 2;
    else return -1;
    if (v.localService) r += 1;
    if (v.default) r += 0.5;
    return r;
  };
  let best: V | null = null;
  let bestRank = -1;
  for (const v of voices) {
    const r = rank(v);
    if (r > bestRank) {
      best = v;
      bestRank = r;
    }
  }
  return best;
}

export function ttsSupported(): boolean {
  return typeof window !== "undefined" && "speechSynthesis" in window && typeof SpeechSynthesisUtterance !== "undefined";
}

/** System voices; resolves after `voiceschanged` when the list loads lazily. */
export function systemVoices(): Promise<SpeechSynthesisVoice[]> {
  if (!ttsSupported()) return Promise.resolve([]);
  const now = window.speechSynthesis.getVoices();
  if (now.length > 0) return Promise.resolve(now);
  return new Promise((resolve) => {
    const done = () => {
      window.speechSynthesis.removeEventListener("voiceschanged", done);
      resolve(window.speechSynthesis.getVoices());
    };
    window.speechSynthesis.addEventListener("voiceschanged", done);
    window.setTimeout(done, 1500);
  });
}

let currentAudio: HTMLAudioElement | null = null;
let currentUrl: string | null = null;
let speakSeq = 0;
/**
 * Ends the utterance in flight. Pausing an `<audio>` element fires neither
 * `ended` nor `error`, and a synthesis call may still be on its way: without
 * this, `speak()` never settled after `stopSpeaking()` and everything that
 * awaits it (the `speaking` flag, the follow-up window, streamed sentences)
 * stayed stuck.
 */
let endCurrent: (() => void) | null = null;

/** Stops whatever is being spoken; the pending `speak()` resolves at once. */
export function stopSpeaking(): void {
  speakSeq += 1;
  speechEnded();
  if (ttsSupported()) window.speechSynthesis.cancel();
  if (currentAudio) {
    currentAudio.pause();
    currentAudio = null;
  }
  if (currentUrl) {
    URL.revokeObjectURL(currentUrl);
    currentUrl = null;
  }
  const end = endCurrent;
  endCurrent = null;
  end?.();
}

/** Resolves when `p` settles or the utterance is stopped, whichever comes first. */
function untilStopped<T>(p: Promise<T>, stopped: Promise<void>): Promise<T | undefined> {
  return Promise.race([p, stopped.then(() => undefined)]);
}

async function speakSystem(text: string, o: SpeakOptions, seq: number, stopped: Promise<void>): Promise<void> {
  if (!ttsSupported()) throw new Error("speechSynthesis unavailable");
  const voices = await untilStopped(systemVoices(), stopped);
  if (seq !== speakSeq || !voices) return;
  const u = new SpeechSynthesisUtterance(text);
  const v = pickVoice(voices, o.lang, o.systemVoice);
  if (v) u.voice = v;
  u.lang = v?.lang ?? o.lang;
  u.rate = Math.min(2, Math.max(0.5, o.ratePct / 100));
  u.pitch = Math.min(2, Math.max(0, o.pitchPct / 100));
  systemSpeechStarted(text.length);
  u.onboundary = (e) => systemSpeechBoundary(e.charIndex);
  await untilStopped(
    new Promise<void>((resolve) => {
      u.onend = () => resolve();
      u.onerror = () => resolve();
      window.speechSynthesis.speak(u);
    }),
    stopped,
  );
  if (seq === speakSeq) speechEnded();
}

async function speakCore(text: string, o: SpeakOptions, seq: number, stopped: Promise<void>): Promise<void> {
  const client = maybeClient();
  if (!client) throw new Error("not connected");
  const voice = o.engine === "OpenAi" ? o.cloudVoice : (o.coreVoice ?? null);
  const r = await untilStopped(
    client.call(
      "voice.synthesize",
      {
        text,
        language: o.lang,
        ...(voice ? { voice } : {}),
        ...(o.explicitEngine ? { engine: o.engine } : {}),
        ...(o.style ? { style: o.style } : {}),
      },
      { timeoutMs: 60_000 },
    ),
    stopped,
  );
  if (seq !== speakSeq || !r) return;
  const bytes = fromBase64(r.audioBase64);
  const url = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: r.mimeType }));
  currentUrl = url;
  const audio = new Audio(url);
  audio.playbackRate = Math.min(2, Math.max(0.5, o.ratePct / 100));
  currentAudio = audio;
  await untilStopped(tapAudioElement(audio), stopped);
  if (seq !== speakSeq) return;
  await untilStopped(
    new Promise<void>((resolve) => {
      audio.onended = () => resolve();
      audio.onerror = () => resolve();
      audio.play().catch(() => resolve());
    }),
    stopped,
  );
  if (seq === speakSeq) speechEnded();
  if (currentUrl === url) {
    URL.revokeObjectURL(url);
    currentUrl = null;
  }
}

/**
 * Speaks `text` (interrupting the previous utterance). Cloud TTS falls back
 * to the system voice when the call fails (no consent, no key, offline).
 */
export async function speak(text: string, o: SpeakOptions): Promise<void> {
  const clean = text.trim();
  if (!clean) return;
  stopSpeaking();
  const seq = speakSeq;
  const stopped = new Promise<void>((resolve) => (endCurrent = resolve));
  try {
    if (o.engine !== "System") {
      try {
        await speakCore(clean, o, seq, stopped);
        return;
      } catch (e) {
        console.warn("core TTS failed, using the system voice", e);
        if (seq !== speakSeq) return;
      }
    }
    try {
      await speakSystem(clean, o, seq, stopped);
    } catch (e) {
      console.warn("TTS unavailable", e);
    }
  } finally {
    if (seq === speakSeq) endCurrent = null;
  }
}
