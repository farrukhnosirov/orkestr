/**
 * Whether a spoken command can start now — answered without loading the
 * voice runtime (`runtime.ts`), so the title-bar mic, the orb and the
 * assistant surface can show it from the startup bundle.
 */
import { useVoiceStore } from "./store";

/** Whether the webview exposes the Web Speech recognition API. */
export function webSpeechAvailable(): boolean {
  if (typeof window === "undefined") return false;
  const w = window as unknown as { SpeechRecognition?: unknown; webkitSpeechRecognition?: unknown };
  return (w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null) !== null;
}

/** Whether a speech engine can run now (selected, consented, available). */
export function sttReady(): boolean {
  const c = useVoiceStore.getState().config;
  if (!c || !c.enabled || c.sttEngine === "Disabled") return false;
  if (c.sttEngine === "WebSpeech") return webSpeechAvailable();
  return true;
}
