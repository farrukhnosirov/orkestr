/**
 * The voice runtime (`controller.ts`: speech pipeline, wake word, barge-in,
 * STT / TTS engines, intent parser, Jarvis conversation) loads on demand:
 * when the voice module is on **and** voice is used — enabled in Settings →
 * Voice (wake word / push-to-talk), a spoken notification, the HUD or the orb
 * talking. Code outside the runtime calls these wrappers instead of importing
 * the controller, so the startup bundle carries none of it.
 */
import { useSyncExternalStore } from "react";
import type { VoiceCommandSource } from "@orkestr/protocol";

import type { ListenOptions } from "./controller";

type Controller = typeof import("./controller");

let loading: Promise<Controller> | null = null;
let loaded: Controller | null = null;
const listeners = new Set<() => void>();

/** Loads the voice runtime once (later calls share the same import). */
export function loadVoiceRuntime(): Promise<Controller> {
  loading ??= import("./controller").then((m) => {
    loaded = m;
    for (const l of listeners) l();
    return m;
  });
  return loading;
}

/** The runtime if it is already loaded (synchronous callers). */
export function voiceRuntime(): Controller | null {
  return loaded;
}

/** Calls `listener` once the runtime is loaded (now, if it already is). */
export function onVoiceRuntimeLoaded(listener: () => void): () => void {
  if (loaded) {
    listener();
    return () => {};
  }
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Re-renders once the voice runtime has been loaded. */
export function useVoiceRuntimeLoaded(): boolean {
  return useSyncExternalStore(subscribe, () => loaded !== null);
}

/** Speaks `text` with the assistant voice (loads the runtime). */
export function say(text: string): Promise<void> {
  return loadVoiceRuntime().then((m) => m.say(text));
}

/** Push-to-talk pressed / mic clicked (loads the runtime). */
export function startListening(source: VoiceCommandSource, opts?: ListenOptions): Promise<void> {
  return loadVoiceRuntime().then((m) => m.startListening(source, opts));
}

/** Push-to-talk released. Nothing to stop before the runtime ran. */
export function stopListening(): Promise<void> {
  return loaded ? loaded.stopListening() : Promise.resolve();
}

/** Cancels a running command. Nothing to cancel before the runtime ran. */
export function cancelVoice(): void {
  loaded?.cancelVoice();
}

/** Silences the assistant. Nothing speaks before the runtime ran. */
export function hushSpeech(): void {
  loaded?.hushSpeech();
}

/** Repeats the last reply. */
export function repeatReply(): void {
  loaded?.repeatReply();
}

/** Answers a pending yes / no confirmation. */
export function answerConfirmation(yes: boolean): Promise<void> {
  return loaded ? loaded.answerConfirmation(yes) : Promise.resolve();
}
