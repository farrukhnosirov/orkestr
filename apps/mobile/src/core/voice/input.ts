/**
 * Voice input path (2.1): the phone's own speech recognizer (Android
 * SpeechRecognizer, offline when the phone has an on-device model) when the
 * user turned it on and the device has one; otherwise — and whenever the
 * recognizer fails to start — record audio and send it to the computer's
 * `voice.transcribe` (the Phase 5 path).
 */
import type { Recorder, SecureKV, SpeechInput } from "../adapters";
import type { RemoteClient } from "../connection";
import { transcribe } from "./executor";

const PREF = "voice.onDevice";

export async function onDeviceSpeechEnabled(kv: SecureKV): Promise<boolean> {
  return (await kv.get(PREF).catch(() => null)) === "1";
}

export async function setOnDeviceSpeech(kv: SecureKV, on: boolean): Promise<void> {
  await kv.set(PREF, on ? "1" : "0");
}

/** BCP-47 tag for the recognizer from the interface language. */
export function speechLocale(language: string): string {
  return language.startsWith("ru") ? "ru-RU" : "en-US";
}

export type VoiceVia = "device" | "core";

export class VoiceInput {
  private via: VoiceVia | null = null;

  constructor(private readonly o: { kv: SecureKV; speech: SpeechInput | null | undefined; recorder: Recorder }) {}

  /** Which path the next `start` takes. */
  async path(): Promise<VoiceVia> {
    if (!this.o.speech || !(await onDeviceSpeechEnabled(this.o.kv))) return "core";
    return (await this.o.speech.availability()).available ? "device" : "core";
  }

  async start(language: string): Promise<VoiceVia> {
    if ((await this.path()) === "device" && this.o.speech) {
      try {
        // Prefer the offline model; the default service is used when there is none.
        await this.o.speech.start(speechLocale(language), true);
        this.via = "device";
        return "device";
      } catch (e) {
        if ((e as { code?: unknown }).code === "permission") throw e;
        /* recognizer unavailable: fall back to recording */
      }
    }
    await this.o.recorder.start();
    this.via = "core";
    return "core";
  }

  /** Ends the utterance: the transcript and where it was recognized. */
  async stop(client: RemoteClient, language: string): Promise<{ text: string; via: VoiceVia; onDevice: boolean }> {
    const via = this.via;
    this.via = null;
    if (via === "device" && this.o.speech) {
      const r = await this.o.speech.stop();
      return { text: r.text.trim(), via: "device", onDevice: r.onDevice };
    }
    const rec = await this.o.recorder.stop();
    return { text: await transcribe(client, rec, language), via: "core", onDevice: false };
  }

  async cancel(): Promise<void> {
    if (this.via === "device") await this.o.speech?.cancel();
    this.via = null;
  }
}
