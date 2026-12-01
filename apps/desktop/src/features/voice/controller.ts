/**
 * Voice command controller (§33, §63 G, ADR-0017): push-to-talk / wake word
 * → speech-to-text → local intent parser → command execution → spoken reply.
 *
 * Privacy (§33): the microphone opens only for (a) local wake-word spotting
 * (audio never leaves the device; templates live in this webview), (b) a
 * command after push-to-talk or the wake word, sent to the consented STT
 * engine, or (c) enrollment / the level meter in Settings. The mic indicator
 * in the title bar shows every open purpose. Audio buffers are dropped right
 * after recognition; only transcripts are logged (`voice.recordCommand`).
 *
 * Barge-in and continuous conversation (ADR-0054): while the assistant
 * speaks or works, the same microphone feeds the core's stop-phrase spotter
 * (`barge/spotter.ts`); «стоп» / «хватит» silence speech and cancel the
 * reply or action, «окей» / «тихо» only silence speech, then a short window
 * listens for the next command. After a reply the assistant re-opens
 * listening without the wake word for the follow-up window; silence, «спасибо,
 * всё» or a stop phrase end the conversation quietly.
 *
 * Wake reliability, several wake phrases and a bounded follow-up (ADR-0056):
 * a watchdog (`wake/health.ts`) restarts a listener whose audio stalled, whose
 * device went away or that failed to open, and resets a pipeline phase that
 * never settled; every await of the listen → recognize → route chain has a
 * timeout. The follow-up window opens once after a reply (6 s by default),
 * noise in it closes it, and only a few real turns chain without the wake word.
 */
import type { BargeHit, Event, StopKind, VoiceCommandSource } from "@orkestr/protocol";
import { topic } from "@orkestr/protocol";

import { maybeClient } from "../../core/client";
import { currentLanguage, t } from "../../i18n";
import { describeError } from "../../i18n/errors";
import { agentName } from "../../lib/coreText";
import { useAppStore } from "../../store/app";
import { usePerfStore } from "../performance/perfStore";
import { useSettingsStore } from "../settings/settingsStore";
import { playSound } from "../sound/engine";
import { assistantOptions } from "./agentVoices";
import type { MicCapture } from "./audio/mic";
import { type Intent, intentId, needsConfirmation, parseConfirmation, parseIntent } from "./intent/parser";
import { realVoiceDeps } from "./pipeline/deps";
import { bindApproval, type CommandResult, confirmationPrompt, executeIntent, precheck, type VoiceDeps } from "./pipeline/executor";
import { assistantResult } from "../assistant/voiceResult";
import { runModuleVoiceCommand } from "../moduleHost/voice";
import { moduleName } from "../../modules/names";
import { isWeakIntent, routeUtterance } from "../assistant/voiceRoute";
import { dailyGreeting } from "../jarvis/greeting";
import { FollowUpChain, isMeaningfulUtterance } from "./pipeline/followUp";
import { isBusy, type MachineEvent, nextPhase } from "./pipeline/machine";
import { speakable } from "./pipeline/summary";
import { type MicPurpose, type VoicePhase, useVoiceStore } from "./store";
import { engineNeedsPcm, SttError, type SttSession, startStt, webSpeechAvailable } from "./stt/engines";
import { type SpeakOptions, speak, speechLang, stopSpeaking } from "./tts/speaker";
import { confirmPending, stopAssistant } from "../assistant/api";
import { useAssistantStore } from "../assistant/store";
import { stopCursor, useCursorStore } from "../cursor/store";
import { jarvisSession } from "../jarvis/session";
import { classifyStop, isConversationEnd, isEchoOf, splitLeadingStop } from "./barge/phrases";
import { type BargeTransport, BargeSpotterClient } from "./barge/spotter";
import { WakeHealth } from "./wake/health";
import { configWakePhrases, matchWakePhrase, wakeVariants } from "./wake/phrases";
import { segmentFrames } from "./wake/segmenter";
import { loadTemplateSets, MIN_ENROLL_SAMPLES, templatesSignature, WakeDetector } from "./wake/spotter";

let deps: VoiceDeps | null = null;
function getDeps(): VoiceDeps {
  deps ??= realVoiceDeps();
  return deps;
}

/** Test seam. */
export function setVoiceDeps(d: VoiceDeps | null): void {
  deps = d;
}

// ---------------------------------------------------------------------------
// Microphone (shared by wake spotting, commands, enrollment, meter).
// ---------------------------------------------------------------------------

/** Timeouts of the listen → recognize → route chain (ADR-0056): the phase always settles. */
export const VOICE_TIMEOUTS = {
  /** Opening the microphone (getUserMedia + the audio graph). */
  micOpenMs: 10_000,
  /** Finishing a recognition (the core's own transcribe timeout is 60 s). */
  transcribeMs: 70_000,
  /** Listing agents for the intent parser (optional context). */
  contextMs: 3000,
} as const;

class VoiceTimeout extends Error {
  readonly code = "failed";
}

/** Rejects with `VoiceTimeout` when `p` does not settle within `ms`. */
function withTimeout<T>(p: Promise<T>, ms: number, what: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new VoiceTimeout(`${what} timed out after ${ms} ms`)), ms);
    p.then(
      (v) => {
        window.clearTimeout(timer);
        resolve(v);
      },
      (e: unknown) => {
        window.clearTimeout(timer);
        reject(e);
      },
    );
  });
}

let mic: MicCapture | null = null;
/** The input device `mic` was opened with (`null`: the system default). */
let micDeviceId: string | null = null;
/** Health of the background wake listener (ADR-0056). */
const wakeHealth = new WakeHealth();
/** Messages received from the microphone worklet (debug: proves the loop runs in the background). */
let micTicks = 0;
let micOpening: Promise<MicCapture> | null = null;
let offLevel: (() => void) | null = null;

function emit(ev: MachineEvent): boolean {
  const s = useVoiceStore.getState();
  const next = nextPhase(s.phase, ev);
  if (next === null) return false;
  s.setRuntime({ phase: next });
  return true;
}

async function openMic(purpose: MicPurpose): Promise<MicCapture> {
  const store = useVoiceStore.getState();
  store.micOn(purpose);
  const wantDevice = store.config?.inputDeviceId ?? null;
  if (mic && !mic.isClosed && !mic.isDead && micDeviceId === wantDevice) return mic;
  // The old stream is gone, or another input device was chosen meanwhile: open a fresh one.
  // (Other users of the old capture re-acquire: the wake listener restarts on a device
  // change, Settings restart their meter / test / recording.)
  if (mic && !micOpening) closeMic();
  if (!micOpening) {
    const cfg = store.config;
    const device = wantDevice;
    let timedOut = false;
    const opening = import("./audio/mic")
      .then(({ MicCapture: Mic }) => Mic.open({ deviceId: device, cpuBudgetPct: cfg?.wake.cpuBudgetPct ?? 2 }))
      .then((m) => {
        // getUserMedia answered after we gave up: do not leave the device open.
        if (timedOut) m.close();
        return m;
      });
    micOpening = withTimeout(opening, VOICE_TIMEOUTS.micOpenMs, "opening the microphone")
      .catch((e: unknown) => {
        if (e instanceof VoiceTimeout) timedOut = true;
        throw e;
      })
      .then(
        (m) => {
          mic = m;
          micDeviceId = device;
          micOpening = null;
          let smoothed = 0;
          wakeHealth.beat(Date.now());
          m.onDead?.(() => onMicDead(m));
          offLevel = m.subscribe((msg) => {
            micTicks += 1;
            wakeHealth.beat(Date.now());
            if (msg.type === "level") {
              // dBFS → 0..1 (−60 dB .. −10 dB), fast attack / slow release.
              const v = Math.min(1, Math.max(0, (msg.db + 60) / 50));
              smoothed = v > smoothed ? v : smoothed * 0.8 + v * 0.2;
              useVoiceStore.getState().setRuntime({ level: smoothed });
            } else if (msg.type === "load") {
              useVoiceStore.getState().setRuntime({ wakeLoadPct: msg.pct });
            }
          });
          // Purposes may have been released while the device was opening.
          if (useVoiceStore.getState().mic.length === 0) closeMic();
          return m;
        },
        (e: unknown) => {
          micOpening = null;
          throw e;
        },
      );
  }
  // Every caller that joined the shared opening gives its own claim back when it fails
  // (not only the one that started it): no purpose stays "on" without a microphone.
  return micOpening.catch((e: unknown) => {
    useVoiceStore.getState().micOff(purpose);
    throw e;
  });
}

function closeMic(): void {
  offLevel?.();
  offLevel = null;
  mic?.close();
  mic = null;
}

function releaseMic(purpose: MicPurpose): void {
  const store = useVoiceStore.getState();
  store.micOff(purpose);
  if (useVoiceStore.getState().mic.length === 0) closeMic();
}

/** The live analyser of the open microphone (HUD waveform), if any. */
export function currentAnalyser(): AnalyserNode | null {
  return mic && !mic.isClosed ? mic.analyser : null;
}

/** Subscribes to the mic (Settings meter / enrollment). Returns the capture and a release function. */
export async function acquireMic(purpose: "enroll" | "meter"): Promise<{ mic: MicCapture; release: () => void }> {
  const m = await openMic(purpose);
  return { mic: m, release: () => releaseMic(purpose) };
}

export function micErrorText(e: unknown): string {
  const code = (e as { code?: string } | null)?.code;
  if (code === "denied") return t("voice:errors.micDenied");
  if (code === "notFound") return t("voice:errors.micNotFound");
  if (code === "unsupported") return t("voice:errors.micUnsupported");
  return t("voice:errors.micFailed");
}

// ---------------------------------------------------------------------------
// Command capture.
// ---------------------------------------------------------------------------

let session: SttSession | null = null;
let sessionSource: VoiceCommandSource | null = null;
/**
 * Generation of the command capture being started. `stopListening` (key
 * released) and `cancelVoice` bump it while the microphone is still opening,
 * so a capture whose trigger already ended never starts recording.
 */
let startGen = 0;
let starting = false;
let pending: Intent | null = null;
let dismissTimer: number | null = null;
let managerWatch: (() => void) | null = null;
/** The capture in progress is a follow-up window (no wake word): silence closes it quietly. */
let followUpCapture = false;
/** Turn counter: a turn interrupted by a hard stop phrase must not speak or show its late result. */
let turnSeq = 0;
/** Speech of the current turn was silenced (barge-in): later sentences are dropped. */
let hushed = false;
/** Lines queued or being spoken (`say()` / `sayWith()`). */
let speechDepth = 0;
/** Speech queue: lines are spoken one after another, a new one never cuts the previous one. */
let speechTail: Promise<void> = Promise.resolve();
/** Bumped by `silence()`: lines queued before it are dropped. */
let speechGen = 0;
/** A pending confirmation question expires after this long without an answer. */
export const CONFIRM_TIMEOUT_MS = 120_000;
let confirmTimer: number | null = null;
/** What the assistant is saying now / said last (self-echo protection). */
let currentSpoken: string | null = null;
let lastSpoken = "";
/** A reply finished: re-open listening for a follow-up once speech is over. */
let followUpArmed = false;
let followUpTimer: number | null = null;
/** Hard end of the follow-up window: nobody started speaking in time (ADR-0056). */
let followUpWindowTimer: number | null = null;
/** The turn being handled came from a follow-up window (no wake word). */
let turnFromFollowUp = false;
/** Follow-up turns in a row (capped by `followUp.maxTurns`). */
const followUpChain = new FollowUpChain();

/** Pause between the end of the assistant's speech and the follow-up window (room echo tail). */
export const FOLLOW_UP_DELAY_MS = 300;
/** Listening window after a stop phrase («стоп, открой ютуб»). */
export const AFTER_STOP_MS = 5000;
/** The follow-up window's hard limit runs this much past the engine's own no-speech limit. */
export const FOLLOW_UP_GRACE_MS = 400;

function clearDismiss(): void {
  if (dismissTimer !== null) window.clearTimeout(dismissTimer);
  dismissTimer = null;
}

function scheduleDismiss(ms: number): void {
  clearDismiss();
  dismissTimer = window.setTimeout(() => {
    const s = useVoiceStore.getState();
    if (s.phase === "result" || s.phase === "error") {
      setPending(null); // an offered follow-up expires with the reply
      emit({ type: "dismiss" });
      if (!s.hudOpen) s.setRuntime({ transcript: "", reply: null });
    }
  }, ms);
}

function lang(): string {
  return speechLang(useVoiceStore.getState().config?.language ?? "auto", currentLanguage());
}

/** Whether a speech engine can run now (selected, consented, available). */
export function sttReady(): boolean {
  const c = useVoiceStore.getState().config;
  if (!c || !c.enabled || c.sttEngine === "Disabled") return false;
  if (c.sttEngine === "WebSpeech") return webSpeechAvailable();
  return true;
}

export interface ListenOptions {
  /** A follow-up window (no wake word): close quietly when nothing is said for this long, ms. */
  followUpMs?: number;
  /** Audio captured just before (barge-in pre-roll). */
  preroll?: readonly Float32Array[];
}

/** Push-to-talk pressed / HUD mic clicked / wake word heard / follow-up window. */
export async function startListening(source: VoiceCommandSource, opts: ListenOptions = {}): Promise<void> {
  const s = useVoiceStore.getState();
  const c = s.config;
  if (!c?.enabled) return;
  if (session) return;
  // Push-to-talk / the wake word while the assistant works: interrupt it and take the new command.
  if (isBusy(s.phase)) {
    if (s.phase !== "thinking" || source === "Typed" || !bargeEnabled()) return;
    interrupt("Hard", { listen: false });
  }
  clearDismiss();
  clearFollowUp();
  stopBarge();
  silence();
  hushed = false;
  if (!sttReady()) {
    // No recognition: open the HUD for a typed command.
    s.setHudOpen(true);
    s.setRuntime({ source: "Typed" });
    // Say why there is no listening (instead of a generic "unavailable").
    if (c.sttEngine === "Disabled" && source !== "Typed") s.setRuntime({ reply: { text: t("voice:errors.sttDisabled"), tone: "info", outcome: "ok" } });
    return;
  }
  if (!emit({ type: "listen" })) return;
  const follow = opts.followUpMs !== undefined;
  followUpCapture = follow;
  if (!follow) followUpChain.reset(); // the wake word / push-to-talk starts a new conversation
  s.setRuntime({
    source,
    transcript: "",
    reply: pending ? s.reply : null,
    followUp: follow ? { until: Date.now() + (opts.followUpMs ?? 0), ms: opts.followUpMs ?? 0 } : null,
  });
  if (source !== "WakeWord" && !follow) playSound("listenStart");
  const gen = ++startGen;
  starting = true;
  try {
    const needPcm = engineNeedsPcm(c.sttEngine);
    const m = needPcm ? await openMic("command") : null;
    if (gen !== startGen) {
      // Released (or cancelled) before the microphone was ready: record nothing.
      releaseMic("command");
      if (useVoiceStore.getState().phase === "listening") emit({ type: "cancel" });
      return;
    }
    if (!needPcm) useVoiceStore.getState().micOn("command");
    session = startStt({
      engine: c.sttEngine,
      lang: lang(),
      mic: m,
      autoEnd: source === "WakeWord" || follow,
      ...(follow ? { noSpeechMs: opts.followUpMs } : {}),
      ...(opts.preroll?.length ? { preroll: opts.preroll } : {}),
      // Right after the wake word: the command may already be on its way («Джарвис, открой ютуб»).
      ...(source === "WakeWord" && !follow && !opts.preroll?.length ? { wakePreroll: true } : {}),
    });
    sessionSource = source;
    const sess = session;
    session.onInterim((text) => useVoiceStore.getState().setRuntime({ transcript: text }));
    session.onAutoEnd(() => void stopListening());
    // The user started talking: the follow-up window extends until they finish.
    session.onSpeech?.(() => {
      clearFollowUpWindow();
      useVoiceStore.getState().setRuntime({ followUp: null });
    });
    // The window is a hard limit: nothing said in time closes it, whatever the engine does.
    if (follow) {
      clearFollowUpWindow();
      followUpWindowTimer = window.setTimeout(() => {
        followUpWindowTimer = null;
        if (session !== sess || !followUpCapture) return;
        session = null;
        followUpCapture = false;
        sess.cancel();
        releaseMic("command");
        closeConversation();
      }, (opts.followUpMs ?? 0) + FOLLOW_UP_GRACE_MS);
    }
  } catch (e) {
    const current = gen === startGen;
    /** Another capture started while this one was opening: its claim and phase are not ours. */
    const other = !current && (starting || session !== null);
    if (!other) releaseMic("command");
    if (current) {
      session = null;
      fail(e instanceof SttError ? sttErrorText(e) : micErrorText(e));
    } else if (!other && useVoiceStore.getState().phase === "listening") {
      // Released while the microphone was opening, and the opening failed: leave «listening».
      emit({ type: "cancel" });
    }
  } finally {
    if (gen === startGen) starting = false;
  }
}

function sttErrorText(e: SttError): string {
  switch (e.code) {
    case "denied":
      return t("voice:errors.micDenied");
    case "network":
      return t("voice:errors.sttNetwork");
    case "noSpeech":
      return t("voice:errors.noSpeech");
    case "unsupported":
      return t("voice:errors.sttUnsupported");
    case "disabled":
      return t("voice:errors.sttDisabled");
    case "noModel":
      return t("voice:errors.sttNoModel");
    default:
      return t("voice:errors.sttFailed");
  }
}

function fail(text: string): void {
  const s = useVoiceStore.getState();
  emit({ type: "fail" });
  s.setRuntime({ reply: { text, tone: "error", outcome: "failed" } });
  playSound("error");
  scheduleDismiss(7000);
}

/** Push-to-talk released (or silence after the wake word). */
export async function stopListening(): Promise<void> {
  const sess = session;
  if (!sess) {
    // Released while the microphone is still opening: abandon that capture.
    if (starting) {
      startGen += 1;
      starting = false;
    }
    return;
  }
  session = null;
  const source = sessionSource ?? "PushToTalk";
  const follow = followUpCapture;
  followUpCapture = false;
  clearFollowUpWindow();
  useVoiceStore.getState().setRuntime({ followUp: null });
  if (!emit({ type: "speechEnd" })) {
    sess.cancel();
    releaseMic("command");
    return;
  }
  playSound("listenEnd");
  let text = "";
  const turn = turnSeq;
  try {
    text = await withTimeout(sess.finish(), VOICE_TIMEOUTS.transcribeMs, "speech recognition");
  } catch (e) {
    if (e instanceof VoiceTimeout) sess.cancel();
    releaseMic("command");
    if (turn !== turnSeq) return; // cancelled while recognizing
    // In the follow-up window a failed, empty or rejected (noise, ADR-0057) recognition
    // just ends the conversation quietly; the window is not re-armed.
    if (follow && (e instanceof VoiceTimeout || (e instanceof SttError && (e.code === "noSpeech" || e.code === "rejected")))) return closeConversation();
    // Noise / music / TV (ADR-0057): stay quiet, at most «не расслышал» in the HUD.
    if (e instanceof SttError && e.code === "rejected") return notHeard();
    fail(e instanceof SttError ? sttErrorText(e) : e instanceof VoiceTimeout ? t("voice:errors.sttFailed") : describeError(e));
    return;
  }
  releaseMic("command");
  // Cancelled (Esc, HUD closed, a hard stop) while recognizing: the late transcript is dropped.
  if (turn !== turnSeq) return;
  let calledAgain = false;
  if (follow) {
    // The wake phrase alone in the window: the user calls the assistant again.
    const wake = matchWakePhrase(text, configuredWakePhrases());
    calledAgain = wake !== null; // «Джарвис, …» in the window starts a new conversation
    if (wake && !wake.rest) {
      closeConversation({ chime: false });
      onWake();
      return;
    }
    // A yes / no to a pending question is an answer, not a stop phrase («окей», «стоп»).
    const answer = awaitingAnswer() && parseConfirmation(text, wakePhrases()) !== null;
    const next = answer ? text.trim() : followUpText(text);
    // Noise, fillers and recognizer hallucinations close the window without a reply.
    if (next === null || !isMeaningfulUtterance(next, { expectingAnswer: awaitingAnswer() })) return closeConversation();
    text = next;
  }
  // A wake pre-roll may carry the wake phrase itself («Джарвис, открой ютуб» said in one go):
  // like «Джарвис, …» in the follow-up window, the intent parser and the router strip it.
  turnFromFollowUp = follow && !calledAgain;
  if (!text) {
    fail(t("voice:errors.noSpeech"));
    return;
  }
  useVoiceStore.getState().setRuntime({ transcript: text });
  emit({ type: "transcript", text });
  sttConfidence = sess.confidence ? sess.confidence() : null;
  sttFollowUp = follow;
  try {
    await handleText(text, source);
  } finally {
    sttConfidence = undefined;
    sttFollowUp = false;
  }
}

/** Recognizer confidence of the utterance being handled (ADR-0057; `undefined`: typed / simulated). */
let sttConfidence: number | null | undefined;
/** The utterance being handled came in the follow-up window (no wake word). */
let sttFollowUp = false;

/** The recording was noise or too unsure to act on: no sound, no speech, a quiet HUD note (ADR-0057). */
function notHeard(): void {
  emit({ type: "cancel" });
  useVoiceStore.getState().setRuntime({ followUp: null, transcript: "", reply: { text: t("voice:errors.notHeard"), tone: "info", outcome: "cancelled" } });
  scheduleDismiss(2500);
}

/** Cancels whatever the pipeline is doing (Esc, HUD close). */
export function cancelVoice(): void {
  const phase = useVoiceStore.getState().phase;
  // The turn in flight (recognition, an AI reply, a command) neither speaks nor shows
  // its late result, and its streamed reply / running computer command is cancelled.
  turnSeq += 1;
  startGen += 1;
  starting = false;
  session?.cancel();
  session = null;
  setPending(null);
  followUpCapture = false;
  followUpArmed = false;
  turnFromFollowUp = false;
  followUpChain.reset();
  clearFollowUp();
  clearFollowUpWindow();
  releaseMic("command");
  silence();
  clearDismiss();
  if (phase === "thinking") {
    void bargeActions.cancelReply().catch(() => undefined);
    if (bargeActions.assistantBusy()) void bargeActions.stopAssistant().catch(() => undefined);
  }
  emit({ type: "cancel" });
  useVoiceStore.getState().setRuntime({ confirmText: null, transcript: "", reply: null, followUp: null });
}

/**
 * Whether a typed command can start now: not while a spoken command is
 * captured, recognized or handled. A follow-up window that only waits for
 * speech gives way to typing.
 */
export function canSubmitTyped(): boolean {
  const phase = useVoiceStore.getState().phase;
  if (phase === "listening") return followUpCapture;
  return nextPhase(phase, { type: "typed", text: "x" }) !== null;
}

/** Drops the command capture in progress (no recognition, no result). */
function abandonCapture(): void {
  startGen += 1;
  starting = false;
  const sess = session;
  session = null;
  followUpCapture = false;
  sess?.cancel();
  clearFollowUpWindow();
  releaseMic("command");
  useVoiceStore.getState().setRuntime({ followUp: null });
}

/**
 * A typed command from the HUD. Returns `false` when it was not taken (the
 * pipeline is listening / recognizing / thinking): the caller keeps the text.
 */
export async function submitTyped(text: string): Promise<boolean> {
  const clean = text.trim();
  if (!clean) return false;
  // Checked before anything is stopped: a refused command must not cut the reply being spoken.
  if (!canSubmitTyped()) return false;
  clearDismiss();
  clearFollowUp();
  silence();
  hushed = false;
  if (useVoiceStore.getState().phase === "listening") {
    // The follow-up window gives way to the typed command (a pending question stays answerable).
    abandonCapture();
    useVoiceStore.getState().setRuntime({ phase: pending && useVoiceStore.getState().confirmText ? "confirm" : "idle" });
  }
  if (!emit({ type: "typed", text: clean })) return false;
  turnFromFollowUp = false;
  followUpChain.reset();
  useVoiceStore.getState().setRuntime({ source: "Typed", transcript: clean, reply: null });
  await handleText(clean, "Typed");
  return true;
}

/**
 * Acceptance seam (§63 G without microphone hardware): runs a transcript
 * through exactly the path a finished speech recognition takes
 * (listen → speechEnd → transcript → intent → execute → spoken reply).
 * No audio is opened. Exposed on `window.__orkestrDebug` only when the
 * `orkestr.debugHooks` local-storage flag is set (see `installVoiceDebugHook`).
 */
export async function simulateTranscript(text: string, source: VoiceCommandSource = "PushToTalk"): Promise<void> {
  const clean = text.trim();
  if (!clean || !useVoiceStore.getState().config?.enabled) return;
  clearDismiss();
  silence();
  if (!emit({ type: "listen" })) return;
  turnFromFollowUp = false;
  useVoiceStore.getState().setRuntime({ source, transcript: "", reply: null });
  emit({ type: "speechEnd" });
  useVoiceStore.getState().setRuntime({ transcript: clean });
  emit({ type: "transcript", text: clean });
  await handleText(clean, source);
}

/** Installs `window.__orkestrDebug.voice` when the debug-hooks flag is on. */
export function installVoiceDebugHook(): () => void {
  let on = false;
  try {
    on = window.localStorage.getItem("orkestr.debugHooks") === "1";
  } catch {
    on = false;
  }
  if (!on) return () => undefined;
  const w = window as unknown as { __orkestrDebug?: Record<string, unknown> };
  w.__orkestrDebug = {
    ...(w.__orkestrDebug ?? {}),
    voice: {
      simulateTranscript,
      /** Same path as a detected wake word (sound + command capture). */
      simulateWake: () => onWake(),
      /** Runs one watchdog check now (as the periodic timer does). */
      checkHealth: () => checkVoiceHealth(),
      cancel: () => cancelVoice(),
      /** Same path as a spotted stop phrase (`Hard` / `Soft`). */
      simulateStop: (kind: StopKind = "Hard") => interrupt(kind),
      state: () => {
        const s = useVoiceStore.getState();
        return {
          enabled: !!s.config?.enabled,
          phase: s.phase,
          transcript: s.transcript,
          reply: s.reply,
          speaking: s.speaking,
          hudOpen: s.hudOpen,
          wakeStatus: s.wakeStatus,
          wakeRestarts: wakeHealth.restarts,
          wakeRestartReason: wakeHealth.lastReason,
          followUpTurns: followUpChain.count,
          followUp: s.followUp,
          interruptedAt: s.interruptedAt,
          barge: barge?.engine ?? null,
          mic: [...s.mic],
          micTicks,
          hidden: document.hidden,
        };
      },
    },
  };
  return () => {
    if (w.__orkestrDebug) delete w.__orkestrDebug.voice;
  };
}

/** Confirmation via the HUD buttons. */
export async function answerConfirmation(yes: boolean): Promise<void> {
  const s = useVoiceStore.getState();
  if (!pending || !s.confirmText) return;
  // The question stays answerable by the buttons while the follow-up window listens for a spoken answer.
  if (s.phase === "listening") {
    abandonCapture();
    s.setRuntime({ phase: "confirm" });
  } else if (s.phase !== "confirm") return;
  const intent = pending;
  setPending(null);
  silence(); // the question being read out is answered
  useVoiceStore.getState().setRuntime({ confirmText: null });
  if (!yes) {
    finish(intent, { outcome: "cancelled", reply: t("voice:reply.cancelled"), tone: "info", projectId: null }, "Typed");
    return;
  }
  emit({ type: "confirmed" });
  await run(intent, useVoiceStore.getState().source ?? "Typed");
}

/** The configured wake phrases («Джарвис», «Эй, Джарвис»…). */
function configuredWakePhrases(): string[] {
  const c = useVoiceStore.getState().config;
  return c ? configWakePhrases(c.wake) : [];
}

/** Every spelling of the wake phrases a transcript may start with (stripped from commands). */
function wakePhrases(): string[] {
  return wakeVariants(configuredWakePhrases());
}

async function intentContext() {
  const app = useAppStore.getState();
  let agents: { id: string; name: string; aliases: string[]; projectId: string }[] = [];
  try {
    // The localized name (what the UI shows, «Тестировщик #1») is matched alongside the stored one.
    agents = (await withTimeout(getDeps().listAgents(null), VOICE_TIMEOUTS.contextMs, "listing agents")).map((a) => {
      const shown = agentName(a.name);
      return { id: a.id, name: a.name, aliases: shown !== a.name ? [shown] : [], projectId: a.projectId };
    });
  } catch {
    /* agent names are optional for parsing */
  }
  return {
    projects: app.projects.map((p) => ({ id: p.id, name: p.name })),
    agents,
    activeProjectId: app.activeProjectId,
    wakePhrases: wakePhrases(),
  };
}

async function handleText(text: string, source: VoiceCommandSource): Promise<void> {
  const s = useVoiceStore.getState();
  const turn = ++turnSeq;
  hushed = false;
  // An answer to a pending confirmation?
  if (pending) {
    const answer = parseConfirmation(text, wakePhrases());
    if (answer) {
      const intent = pending;
      setPending(null);
      s.setRuntime({ confirmText: null });
      if (answer === "no") {
        finish(intent, { outcome: "cancelled", reply: t("voice:reply.cancelled"), tone: "info", projectId: null }, source);
        return;
      }
      await run(intent, source);
      return;
    }
    setPending(null); // something else was said: treat it as a new command
    s.setRuntime({ confirmText: null });
  }
  // Approve/reject are bound to the approval read out in the prompt (exact id).
  const intent = bindApproval(parseIntent(text, await intentContext()), getDeps());
  // Stop phrases first (ADR-0054): «хватит» / «замолчи» never reach the command
  // matcher or its «Вы имели в виду» near-miss confirmation (ADR-0055). A strong
  // Orkestr intent («стоп всё», «останови проект X») still wins. A yes / no to the
  // assistant's own pending question («окей», «нет») is an answer, not a stop phrase:
  // it is routed to the assistant like the same answer to an Orkestr question.
  const answersAssistant = assistantAwaitingAnswer() && parseConfirmation(text, wakePhrases()) !== null;
  const stop = !answersAssistant && source !== "Typed" && s.config && isWeakIntent(intent) ? classifyStop(text, s.config.barge) : null;
  if (stop) {
    if (useAssistantStore.getState().pending) await confirmPending(false).catch(() => null);
    interrupt(stop.kind, { listen: false });
    finish(intent, { outcome: "cancelled", reply: t("voice:reply.cancelled"), tone: "info", projectId: null }, source);
    return;
  }
  // Voice commands of running external modules: an exact phrase runs the module command.
  const viaModule = await runModuleVoiceCommand(text, wakePhrases());
  if (viaModule.matched) {
    if (turn !== turnSeq) return;
    const module = moduleName(viaModule.def.moduleId);
    finish(
      intent,
      viaModule.ok
        ? { outcome: "ok", reply: t("voice:reply.moduleCommand", { module }), tone: "ok", projectId: null }
        : {
            outcome: "failed",
            reply: t("voice:reply.moduleCommandFailed", { module, error: viaModule.error === undefined ? "" : describeError(viaModule.error) }),
            tone: "error",
            projectId: null,
          },
      source,
    );
    return;
  }
  // Computer assistant (ADR-0035): computer commands, its confirmations and AI plans.
  // Jarvis (ADR-0049): AI conversation replies stream into the HUD and are spoken sentence by sentence.
  const viaAssistant = await routeUtterance(text, intent, wakePhrases(), {
    ...(source !== "Typed" && sttConfidence !== undefined ? { confidence: sttConfidence, followUp: sttFollowUp } : {}),
    // A cancelled / interrupted turn neither speaks nor shows the rest of its streamed reply.
    speak: (sentence) => (turn === turnSeq ? say(sentence) : Promise.resolve()),
    onPartial: (partial) => {
      if (partial && turn === turnSeq) useVoiceStore.getState().setRuntime({ reply: { text: partial, tone: "info", outcome: "ok" } });
    },
  }).catch(() => null);
  if (turn !== turnSeq) return; // interrupted by a stop phrase while it ran
  if (viaAssistant?.unheard) {
    // Too unsure to act on (ADR-0057). Inside the follow-up window this closes the
    // conversation quietly and does not re-arm it (ADR-0056).
    if (sttFollowUp) closeConversation();
    else notHeard();
    return;
  }
  if (viaAssistant) {
    finish(intent, assistantResult(viaAssistant), source);
    for (const extra of viaAssistant.speak) void say(extra);
    return;
  }
  const pre = precheck(intent, getDeps());
  if (pre) {
    finish(intent, pre, source);
    return;
  }
  if (needsConfirmation(intent)) {
    setPending(intent, { question: true });
    const prompt = confirmationPrompt(intent, getDeps());
    emit({ type: "needsConfirm" });
    s.setRuntime({ confirmText: prompt, reply: null });
    playSound("approval");
    if (source !== "Typed") followUpArmed = true; // the spoken answer needs no wake word
    void say(`${prompt} ${t("voice:confirm.sayYesNo")}`);
    if (speechDepth === 0) scheduleFollowUp();
    void record(text, intent, "needsConfirmation", source, null);
    return;
  }
  await run(intent, source);
}

async function run(intent: Intent, source: VoiceCommandSource): Promise<void> {
  const turn = turnSeq;
  let r: CommandResult;
  try {
    r = await executeIntent(intent, getDeps());
  } catch (e) {
    r = { outcome: "failed", reply: t("voice:reply.failed", { error: describeError(e) }), tone: "error", projectId: null };
  }
  if (turn !== turnSeq) return;
  finish(intent, r, source);
}

function finish(intent: Intent, r: CommandResult, source: VoiceCommandSource): void {
  const s = useVoiceStore.getState();
  if (s.phase === "thinking") emit({ type: "done" });
  else if (s.phase === "confirm") {
    emit({ type: "confirmed" });
    emit({ type: "done" });
  } else s.setRuntime({ phase: "result" });
  // first request of the day: «Доброе утро, сэр.» before the reply (Jarvis setting)
  const hello = r.outcome !== "cancelled" && !r.spoken ? dailyGreeting() : null;
  const reply = hello ? `${hello} ${r.reply}` : r.reply;
  s.setRuntime({ reply: { text: reply, tone: r.tone, outcome: r.outcome } });
  s.pushHistory({ transcript: s.transcript, reply, tone: r.tone, source });
  playSound(r.tone === "error" ? "error" : r.outcome === "cancelled" ? "listenEnd" : "completion");
  if (!r.spoken) void say(reply);
  void record(s.transcript, intent, r.outcome, source, r.projectId);
  if (r.managerReply) watchManagerReply(r.managerReply.projectId, r.managerReply.messageId);
  // An offered next step ("Show the errors?"): a spoken "yes" runs it.
  if (r.followUp) setPending(r.followUp);
  scheduleDismiss(r.managerReply ? 60_000 : r.followUp ? 15_000 : 9000);
  // Continuous conversation: listen once more after the reply — only after a real
  // answer, and only a few turns in a row (ADR-0056); then the wake word is needed.
  const fromFollowUp = turnFromFollowUp;
  turnFromFollowUp = false;
  if (source === "Typed") followUpChain.reset();
  else if (followUpChain.afterTurn({ fromFollowUp, outcome: r.outcome }, s.config?.followUp.maxTurns ?? 3)) {
    followUpArmed = true;
    if (speechDepth === 0) scheduleFollowUp();
  }
}

/** Says the current reply again (Jarvis card "Repeat"). Keeps the card open while it speaks. */
export function repeatReply(): void {
  const s = useVoiceStore.getState();
  const text = s.reply?.text ?? s.confirmText;
  if (!text) return;
  if (s.phase === "result" || s.phase === "error") scheduleDismiss(9000);
  void say(text);
}

/**
 * Speaks a reply with the active TTS engine (when spoken replies are on).
 * Lines are queued: several replies in a row («Открываю», «Готово, сэр»)
 * are all said, one after another. Resolves when this line was said (or
 * dropped by `silence()`).
 */
export function say(text: string): Promise<void> {
  const c = useVoiceStore.getState().config;
  const opts = assistantOptions();
  if (!c?.spokenReplies || !opts || hushed) return Promise.resolve();
  return enqueueSpeech(speakable(text, 260), opts);
}

/**
 * Speaks a line with explicit options (a notification in an agent's voice)
 * through the same queue: it raises `speaking`, so Esc and stop phrases
 * silence it, and it never cuts a reply (nor is cut by the next line).
 */
export function sayWith(text: string, opts: SpeakOptions): Promise<void> {
  return enqueueSpeech(text.trim(), opts);
}

async function enqueueSpeech(line: string, opts: SpeakOptions): Promise<void> {
  if (!line) return;
  const gen = speechGen;
  speechDepth += 1;
  useVoiceStore.getState().setRuntime({ speaking: true });
  const turn = speechTail.then(async () => {
    if (gen !== speechGen) return; // silenced while it waited
    currentSpoken = line;
    lastSpoken = line;
    await speak(line, opts);
  });
  speechTail = turn.catch(() => undefined);
  try {
    await turn;
  } finally {
    // A silenced generation already reset the counters (and a newer line may be speaking).
    if (gen === speechGen) {
      speechDepth = Math.max(0, speechDepth - 1);
      if (speechDepth === 0) {
        currentSpoken = null;
        useVoiceStore.getState().setRuntime({ speaking: false });
        scheduleFollowUp();
      }
    }
  }
}

/** Stops the line being spoken and drops the queued ones. */
function silence(): void {
  speechGen += 1;
  speechTail = Promise.resolve();
  speechDepth = 0;
  currentSpoken = null;
  stopSpeaking();
  if (useVoiceStore.getState().speaking) useVoiceStore.getState().setRuntime({ speaking: false });
}

/**
 * Sets the pending Orkestr intent. A confirmation question (`question`)
 * stays open until it is answered — by voice or the buttons — or until
 * `CONFIRM_TIMEOUT_MS` passes without an answer.
 */
function setPending(next: Intent | null, o: { question?: boolean } = {}): void {
  pending = next;
  if (confirmTimer !== null) window.clearTimeout(confirmTimer);
  confirmTimer = null;
  if (!next || !o.question) return;
  confirmTimer = window.setTimeout(() => {
    confirmTimer = null;
    if (pending !== next) return;
    pending = null;
    const s = useVoiceStore.getState();
    if (s.phase === "listening" && followUpCapture) abandonCapture();
    if (s.phase === "confirm" || (s.phase === "listening" && !session)) emit({ type: "cancel" });
    s.setRuntime({ confirmText: null });
  }, CONFIRM_TIMEOUT_MS);
}

/** The computer assistant waits for a yes / no (a risky run, «Вы имели в виду…?», a plan under review). */
function assistantAwaitingAnswer(): boolean {
  const a = useAssistantStore.getState();
  return a.pending !== null || (a.plan !== null && a.ranPlanId !== a.plan.planId);
}

/** Someone waits for a yes / no: short answers («да») count in the follow-up window. */
function awaitingAnswer(): boolean {
  return pending !== null || assistantAwaitingAnswer();
}

// ---------------------------------------------------------------------------
// Barge-in (ADR-0054).
// ---------------------------------------------------------------------------

/** What barge-in may cancel (test seam). */
export interface BargeActions {
  /** Stops the AI reply being streamed. */
  cancelReply: () => Promise<void>;
  /** A computer command (multi-step) is running. */
  assistantBusy: () => boolean;
  stopAssistant: () => Promise<void>;
  /** Cursor capture mode is running. */
  cursorActive: () => boolean;
  stopCursor: () => Promise<void>;
}

const realBargeActions: BargeActions = {
  cancelReply: () => jarvisSession.cancel(),
  assistantBusy: () => useAssistantStore.getState().busy,
  stopAssistant: () => stopAssistant(),
  cursorActive: () => useCursorStore.getState().active,
  stopCursor: async () => {
    await stopCursor();
  },
};
let bargeActions: BargeActions = realBargeActions;

function coreBargeTransport(): BargeTransport {
  return {
    start: async () => {
      const client = maybeClient();
      if (!client) return { sessionId: null, engine: null, reason: "offline" };
      return client.call("voice.bargeStart", {});
    },
    feed: async (sessionId, pcmBase64, spoken) => {
      const client = maybeClient();
      if (!client) throw new Error("offline");
      return client.call("voice.bargeFeed", { sessionId, pcmBase64, ...(spoken ? { spoken } : {}) });
    },
    stop: async (sessionId) => {
      await maybeClient()?.call("voice.bargeStop", { sessionId });
    },
  };
}
let bargeTransport: BargeTransport | null = null;

/** Test seams. */
export function setBargeTransport(t: BargeTransport | null): void {
  bargeTransport = t;
}
export function setBargeActions(a: BargeActions | null): void {
  bargeActions = a ?? realBargeActions;
}

let barge: BargeSpotterClient | null = null;
let bargeGen = 0;
/** A start in flight (opening the mic / the core session). */
let bargeStarting = false;
/** No offline engine could spot phrases: do not retry before this time (epoch ms). */
let bargeRetryAt = 0;

function bargeEnabled(): boolean {
  const c = useVoiceStore.getState().config;
  return !!c?.enabled && !!c.barge?.enabled;
}

/** Whether the spotter should run now: the assistant speaks, works, or controls the cursor. */
export function bargeWanted(): boolean {
  if (!bargeEnabled()) return false;
  const s = useVoiceStore.getState();
  if (s.phase === "listening" || s.phase === "transcribing" || session || s.mic.includes("enroll")) return false;
  return s.speaking || s.phase === "thinking" || bargeActions.cursorActive();
}

/** Starts or stops the stop-phrase spotter to match the state. Idempotent. */
export async function syncBarge(): Promise<void> {
  const want = bargeWanted();
  if (!want) {
    stopBarge();
    return;
  }
  if (barge?.running || bargeStarting || Date.now() < bargeRetryAt) return;
  const gen = ++bargeGen;
  barge = null;
  bargeStarting = true;
  try {
    const m = await openMic("barge");
    if (gen !== bargeGen || !bargeWanted()) {
      if (gen === bargeGen) releaseMic("barge");
      return;
    }
    const client = await BargeSpotterClient.start({
      transport: bargeTransport ?? coreBargeTransport(),
      mic: m,
      spoken: () => currentSpoken,
      onHit: (hit, preroll) => onBargeHit(hit, preroll),
      // A command capture that started meanwhile keeps recording.
      releaseRecording: () => {
        if (!session) m.setRecording(false);
      },
    });
    if (!client) {
      bargeRetryAt = Date.now() + 30_000;
      if (gen === bargeGen) releaseMic("barge");
      return;
    }
    if (gen !== bargeGen || !bargeWanted()) {
      client.stop();
      if (gen === bargeGen) releaseMic("barge");
      return;
    }
    barge = client;
  } catch {
    if (gen === bargeGen) releaseMic("barge");
    bargeRetryAt = Date.now() + 30_000;
  } finally {
    if (gen === bargeGen) bargeStarting = false;
  }
}

function stopBarge(): void {
  bargeGen += 1;
  bargeStarting = false;
  const b = barge;
  barge = null;
  b?.stop();
  if (useVoiceStore.getState().mic.includes("barge")) releaseMic("barge");
}

function onBargeHit(hit: BargeHit, preroll: Float32Array[]): void {
  barge = null;
  releaseMic("barge");
  // Final self-echo guard on the client (the core checks the sentence being spoken too).
  const c = useVoiceStore.getState().config;
  if (c && classifyStop(hit.heard, c.barge, currentSpoken) === null && classifyStop(hit.phrase, c.barge, currentSpoken) === null) return;
  interrupt(hit.kind, { preroll });
}

/**
 * Interrupts the assistant: silences speech at once; a hard stop (or a soft
 * one with "soft phrases cancel actions") also cancels the streamed reply,
 * the running computer command and cursor control. Nothing is said
 * («Слушаю, сэр.» is not spoken); the circle plays the "interrupted"
 * animation and listens for the next command for a few seconds.
 */
export function interrupt(kind: StopKind, o: { listen?: boolean; preroll?: readonly Float32Array[] } = {}): void {
  const s = useVoiceStore.getState();
  const c = s.config;
  stopBarge();
  clearFollowUp();
  followUpArmed = false;
  hushed = true;
  silence();
  const cancelActions = kind === "Hard" || !!c?.barge.softCancelsActions;
  const cursor = bargeActions.cursorActive();
  if (cursor) void bargeActions.stopCursor().catch(() => undefined);
  if (cancelActions) {
    turnSeq += 1; // the turn in flight neither speaks nor shows its late result
    void bargeActions.cancelReply().catch(() => undefined);
    if (bargeActions.assistantBusy()) void bargeActions.stopAssistant().catch(() => undefined);
    setPending(null);
    if (s.phase === "thinking" || s.phase === "confirm") emit({ type: "cancel" });
    s.setRuntime({ confirmText: null });
  }
  s.setRuntime({ speaking: false, interruptedAt: Date.now() });
  const listen = o.listen ?? true;
  if (listen && !isBusy(useVoiceStore.getState().phase) && sttReady()) {
    void startListening("WakeWord", { followUpMs: AFTER_STOP_MS, ...(o.preroll ? { preroll: o.preroll } : {}) });
  }
}

/** Esc / a click on the circle while it speaks: silence speech only (a running action goes on). */
export function hushSpeech(): void {
  if (!useVoiceStore.getState().speaking) return;
  interrupt("Soft", { listen: false });
}

// ---------------------------------------------------------------------------
// Continuous conversation (ADR-0054).
// ---------------------------------------------------------------------------

function clearFollowUp(): void {
  if (followUpTimer !== null) window.clearTimeout(followUpTimer);
  followUpTimer = null;
}

function clearFollowUpWindow(): void {
  if (followUpWindowTimer !== null) window.clearTimeout(followUpWindowTimer);
  followUpWindowTimer = null;
}

/** After a reply: re-open listening (no wake word) for the follow-up window. */
function scheduleFollowUp(): void {
  if (!followUpArmed || speechDepth > 0) return;
  followUpArmed = false;
  const c = useVoiceStore.getState().config;
  if (!c?.followUp?.enabled || !sttReady()) return;
  clearFollowUp();
  followUpTimer = window.setTimeout(() => {
    followUpTimer = null;
    const s = useVoiceStore.getState();
    if ((s.phase !== "result" && s.phase !== "confirm") || s.speaking || session) return;
    void startListening("WakeWord", { followUpMs: c.followUp.windowSecs * 1000 });
  }, FOLLOW_UP_DELAY_MS);
}

/**
 * A follow-up utterance: `null` ends the conversation (a stop phrase alone,
 * «спасибо, всё», the assistant's own echo), otherwise the command to run
 * («стоп, открой ютуб» → «открой ютуб»).
 */
export function followUpText(text: string): string | null {
  const c = useVoiceStore.getState().config;
  const clean = text.trim();
  if (!clean) return null;
  if (isEchoOf(clean, lastSpoken)) return null;
  if (isConversationEnd(clean)) return null;
  if (c) {
    const lead = splitLeadingStop(clean, c.barge);
    if (lead) return lead.rest && !isConversationEnd(lead.rest) ? lead.rest : null;
    if (classifyStop(clean, c.barge)) return null;
  }
  return clean;
}

/** Silence / noise / an ending in the follow-up window: close without a word (the wake word is needed again). */
function closeConversation(o: { chime?: boolean } = {}): void {
  const s = useVoiceStore.getState();
  clearFollowUpWindow();
  followUpChain.reset();
  turnFromFollowUp = false;
  if (pending && s.confirmText) {
    // A confirmation question is never dropped silently: its card (and the yes / no
    // buttons) stays until an explicit answer or `CONFIRM_TIMEOUT_MS`.
    s.setRuntime({ phase: "confirm", followUp: null, transcript: "" });
  } else {
    emit({ type: "cancel" });
    setPending(null);
    s.setRuntime({ followUp: null, confirmText: null, transcript: "", reply: null });
  }
  if ((o.chime ?? true) && s.config?.followUp.chimeOnClose) playSound("listenEnd");
}

async function record(transcript: string, intent: Intent, outcome: string, source: VoiceCommandSource, projectId: string | null): Promise<void> {
  const client = maybeClient();
  if (!client || !transcript) return;
  try {
    await client.call("voice.recordCommand", {
      transcript: transcript.slice(0, 500),
      intent: intentId(intent),
      outcome,
      source,
      ...(projectId ? { projectId } : {}),
    });
  } catch (e) {
    console.warn("voice.recordCommand failed", e);
  }
}

/** Speaks the Manager's reply to a voice question when it arrives (≤ 2 min). */
function watchManagerReply(projectId: string, messageId: string): void {
  managerWatch?.();
  const client = maybeClient();
  if (!client) return;
  const timer = window.setTimeout(() => stop(), 120_000);
  const off = client.subscribe([topic.project(projectId)], (ev: Event) => {
    if (ev.kind !== "ManagerMessageAdded") return;
    const m = ev.payload.message;
    if (m.id !== messageId || !m.text.trim()) return;
    stop();
    const text = speakable(m.text, 400);
    const s = useVoiceStore.getState();
    s.setRuntime({ reply: { text, tone: "info", outcome: "ok" } });
    if (s.phase === "idle") s.setRuntime({ phase: "result" });
    void say(text);
    scheduleDismiss(15_000);
  });
  function stop() {
    window.clearTimeout(timer);
    off();
    if (managerWatch === stop) managerWatch = null;
  }
  managerWatch = stop;
}

// ---------------------------------------------------------------------------
// Wake word (local spotting).
// ---------------------------------------------------------------------------

let wakeOff: (() => void) | null = null;
let detector: WakeDetector | null = null;
let wakeKey = "";
/** Generation of the latest sync: a start that resolves after a newer sync is superseded. */
let wakeGen = 0;
/** The start in flight (opening the mic), shared by syncs with the same key. */
let wakeStarting: { key: string; promise: Promise<void> } | null = null;
/** A watchdog restart is in progress (Settings shows «Перезапуск слушателя…»). */
let wakeRestarting = false;

/** Whether the wake listener should run with the current config and performance mode. */
export function wakeWanted(): { run: boolean; status: "off" | "needsEnrollment" | "pausedBattery" | "ok" } {
  const c = useVoiceStore.getState().config;
  if (!c?.enabled || !c.wake.enabled) return { run: false, status: "off" };
  if (!loadTemplateSets().some((s) => s.samples.length >= MIN_ENROLL_SAMPLES)) return { run: false, status: "needsEnrollment" };
  // The effective mode counts: auto Battery Saver on battery switches it without changing the user's choice.
  const inBatterySaver = usePerfStore.getState().mode === "BatterySaver" || useSettingsStore.getState().settings?.performanceMode === "BatterySaver";
  if (c.wake.pauseOnBatterySaver && inBatterySaver) return { run: false, status: "pausedBattery" };
  return { run: true, status: "ok" };
}

/** (Re)starts or stops the wake listener to match the config. Idempotent. */
export async function syncWakeListener(): Promise<void> {
  const want = wakeWanted();
  const c = useVoiceStore.getState().config;
  const key = want.run && c ? `${c.wake.sensitivity}|${c.wake.cpuBudgetPct}|${c.inputDeviceId ?? ""}|${templatesSignature()}` : "";
  // Same target as the start in flight: share it (one segment subscription only).
  if (wakeStarting && wakeStarting.key === key && key !== "") return wakeStarting.promise;
  if (key === wakeKey && !wakeStarting && (want.run ? wakeOff !== null : wakeOff === null)) {
    // Not running either way, but the reason may have changed (off → paused on battery,
    // samples missing at start-up): the status follows it.
    const status = want.status === "ok" ? "off" : want.status;
    if (!want.run && useVoiceStore.getState().wakeStatus !== status) useVoiceStore.getState().setRuntime({ wakeStatus: status });
    return;
  }
  stopWake();
  const gen = ++wakeGen;
  wakeKey = key;
  wakeStarting = null;
  const s = useVoiceStore.getState();
  if (!want.run || !c) {
    wakeRestarting = false;
    s.setRuntime({ wakeStatus: want.status === "ok" ? "off" : want.status });
    return;
  }
  detector = new WakeDetector(loadTemplateSets(), c.wake.sensitivity);
  s.setRuntime({ wakeStatus: wakeRestarting ? "restarting" : "starting", wakeError: null });
  const promise = startWake(gen, c.wake.cpuBudgetPct);
  wakeStarting = { key, promise };
  return promise;
}

/**
 * Opens the mic for wake spotting. A start superseded while the mic was
 * opening (wake word off, Battery Saver, device change, shutdown) gives its
 * "wake" claim back unless a newer start owns it — otherwise the microphone
 * stayed open with no consumer.
 */
async function startWake(gen: number, cpuBudgetPct: number): Promise<void> {
  const s = useVoiceStore.getState();
  const current = () => gen === wakeGen;
  /** A newer sync either holds the listener or is opening it: the "wake" claim is theirs. */
  const newerOwnsMic = () => wakeOff !== null || wakeStarting !== null;
  try {
    const m = await openMic("wake");
    if (!current()) {
      if (!newerOwnsMic()) releaseMic("wake");
      return;
    }
    m.setBudget(cpuBudgetPct);
    m.setSegmenting(true);
    const unsub = m.subscribe((msg) => {
      if (msg.type !== "segment" || !detector) return;
      const st = useVoiceStore.getState();
      // While a command is captured/recognized, or during enrollment, segments are not wake candidates.
      // While the assistant works (thinking), the wake word interrupts it (barge-in) and starts a new command.
      if (st.phase === "listening" || st.phase === "transcribing" || st.mic.includes("enroll")) return;
      if (st.phase === "thinking" && !bargeEnabled()) return;
      const hit = detector.detect(segmentFrames(msg), Date.now(), msg.early);
      if (hit) onWake();
    });
    const releaseKeepAlive = holdKeepAlive();
    wakeOff = () => {
      unsub();
      releaseKeepAlive();
      releaseMic("wake");
    };
    wakeRestarting = false;
    wakeHealth.started(Date.now());
    s.setRuntime({ wakeStatus: "listening", wakeError: null });
  } catch (e) {
    if (!current()) {
      if (!newerOwnsMic()) releaseMic("wake");
      return;
    }
    releaseMic("wake");
    wakeRestarting = false;
    wakeHealth.failed(Date.now());
    console.warn("[voice] wake listener could not open the microphone", e);
    s.setRuntime({ wakeStatus: "error", wakeError: micErrorText(e) });
  } finally {
    if (current()) wakeStarting = null;
  }
}

/**
 * Holds a Web Lock while the wake listener runs: Chromium never freezes a
 * page that holds one, so the listener keeps working while the window is
 * minimized or hidden to the tray (with the WebView2 throttling switches of
 * `webview_policy.rs`). Returns the release function.
 */
function holdKeepAlive(): () => void {
  let release: (() => void) | null = null;
  try {
    const locks = (navigator as Navigator & { locks?: LockManager }).locks;
    void locks?.request("orkestr.voice.wake", () => new Promise<void>((resolve) => (release = resolve))).catch(() => undefined);
  } catch {
    /* no Web Locks: nothing to hold */
  }
  return () => release?.();
}

function stopWake(): void {
  wakeOff?.();
  wakeOff = null;
  detector = null;
}

function onWake(): void {
  playSound("wake");
  void startListening("WakeWord");
}

// ---------------------------------------------------------------------------
// Watchdog (ADR-0056): the wake listener never dies silently.
// ---------------------------------------------------------------------------

/** How often the watchdog checks the listener and the pipeline phase. */
export const WATCHDOG_INTERVAL_MS = 2000;

/** The microphone stream ended or its audio graph stopped (unplugged, sleep, driver reset). */
function onMicDead(m: MicCapture): void {
  if (m !== mic) return;
  wakeHealth.signal("ended");
  checkVoiceHealth();
}

/**
 * Restarts the wake listener: closes the microphone (when nothing else
 * uses it) and opens it again. Never cuts a command being captured — the
 * next check retries.
 */
async function restartWakeListener(reason: string): Promise<void> {
  const s = useVoiceStore.getState();
  if (session || starting || s.mic.includes("enroll") || s.mic.includes("meter")) {
    if (reason === "ended" || reason === "device") wakeHealth.signal(reason);
    return;
  }
  console.warn(`[voice] wake listener restart (${reason})`);
  wakeRestarting = true;
  s.setRuntime({ wakeStatus: "restarting", wakeError: null });
  stopWake();
  stopBarge();
  // Supersede a start in flight and force a fresh device.
  wakeKey = "";
  wakeGen += 1;
  wakeStarting = null;
  closeMic();
  await syncWakeListener();
}

/**
 * A phase that never settled (a recognition or reply that hung): back to
 * idle so the wake word and push-to-talk work again. A late result of that
 * turn is dropped.
 */
function recoverStuckPhase(phase: VoicePhase, stuckMs: number): void {
  console.warn(`[voice] pipeline phase "${phase}" stuck for ${Math.round(stuckMs / 1000)} s: resetting`);
  turnSeq += 1;
  cancelVoice();
}

/** One watchdog pass (the periodic timer; also after device / visibility events). */
export function checkVoiceHealth(now = Date.now()): void {
  const s = useVoiceStore.getState();
  const actions = wakeHealth.check(now, { wanted: wakeWanted().run, status: s.wakeStatus, phase: s.phase });
  for (const a of actions) {
    if (a.type === "resetPhase") recoverStuckPhase(a.phase, a.stuckMs);
    else void restartWakeListener(a.reason);
  }
}

/**
 * Runs the watchdog: a periodic check, plus immediate ones when audio
 * devices change and when the window becomes visible again (after sleep).
 * Returns the stop function.
 */
export function installVoiceWatchdog(): () => void {
  const timer = window.setInterval(() => checkVoiceHealth(), WATCHDOG_INTERVAL_MS);
  let deviceTimer: number | null = null;
  const onDeviceChange = () => {
    if (deviceTimer !== null) window.clearTimeout(deviceTimer);
    // Devices settle in bursts: react once, a moment later.
    deviceTimer = window.setTimeout(() => {
      deviceTimer = null;
      const s = useVoiceStore.getState();
      // The default device may have changed; a failed listener may now find its device.
      if (s.wakeStatus === "error" || (s.wakeStatus === "listening" && !s.config?.inputDeviceId) || mic?.isDead) {
        wakeHealth.signal("device");
        checkVoiceHealth();
      }
    }, 1500);
  };
  const onVisible = () => {
    if (document.visibilityState === "visible") checkVoiceHealth();
  };
  const media = typeof navigator !== "undefined" ? navigator.mediaDevices : undefined;
  media?.addEventListener?.("devicechange", onDeviceChange);
  document.addEventListener("visibilitychange", onVisible);
  return () => {
    window.clearInterval(timer);
    if (deviceTimer !== null) window.clearTimeout(deviceTimer);
    media?.removeEventListener?.("devicechange", onDeviceChange);
    document.removeEventListener("visibilitychange", onVisible);
  };
}

/** Stops everything (core disconnect / unmount). */
export function shutdownVoice(): void {
  cancelVoice();
  stopBarge();
  stopWake();
  wakeKey = "";
  wakeRestarting = false;
  // Supersede a start still opening the mic: it releases its claim when it lands.
  wakeGen += 1;
  wakeStarting = null;
  managerWatch?.();
  closeMic();
  useVoiceStore.getState().setRuntime({ wakeStatus: "off" });
}

/**
 * Keeps the barge-in spotter in sync with the voice state (speaking /
 * thinking) and cursor control. Returns the unsubscribe function.
 */
export function installBargeWatcher(): () => void {
  const sync = () => void syncBarge();
  const offVoice = useVoiceStore.subscribe((st, prev) => {
    if (st.speaking !== prev.speaking || st.phase !== prev.phase || st.config !== prev.config || st.mic !== prev.mic) sync();
  });
  const offCursor = useCursorStore.subscribe((st, prev) => {
    if (st.active !== prev.active || st.status !== prev.status) sync();
  });
  sync();
  return () => {
    offVoice();
    offCursor();
    stopBarge();
  };
}
