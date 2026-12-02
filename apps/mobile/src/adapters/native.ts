/** Core adapters over the local `OrkestrNative` module (Android Keystore keys, on-device speech). */
import { b64uDecode, b64uEncode } from "@orkestr/client";

import { OrkestrNative, type OrkestrNativeModule } from "../../modules/orkestr-native";
import { BiometricDeniedError, KeyInvalidatedError, type PlatformKeys, type SpeechInput } from "../core";

const codeOf = (e: unknown) => (e as { code?: unknown }).code;

/** Android Keystore keys; `null` when the module is not in this build (iOS, old dev client). */
export function nativePlatformKeys(prompt: { subtitle: () => string; cancel: () => string }, mod: OrkestrNativeModule | null = OrkestrNative): PlatformKeys | null {
  if (!mod) return null;
  return {
    async available() {
      try {
        return mod.keystoreInfo().apiLevel >= 28;
      } catch {
        return false;
      }
    },
    async generate(alias, opts) {
      const r = await mod.generateKey(alias, opts.biometric);
      return { publicKey: b64uDecode(r.publicKey), securityLevel: r.securityLevel };
    },
    async sign(alias, data) {
      return b64uDecode(await mod.sign(alias, b64uEncode(data)));
    },
    async signWithBiometric(alias, data, title) {
      try {
        return b64uDecode(await mod.signWithBiometric(alias, b64uEncode(data), title, prompt.subtitle(), prompt.cancel()));
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        if (codeOf(e) === "ERR_BIOMETRIC_DENIED") throw new BiometricDeniedError(msg);
        if (codeOf(e) === "ERR_KEY_INVALIDATED") throw new KeyInvalidatedError(msg);
        throw e;
      }
    },
    async delete(alias) {
      await mod.deleteKey(alias);
    },
  };
}

/** Android SpeechRecognizer; `null` without the module. */
export function nativeSpeechInput(mod: OrkestrNativeModule | null = OrkestrNative): SpeechInput | null {
  if (!mod) return null;
  let pending: Promise<{ text: string; onDevice: boolean }> | null = null;
  return {
    async availability() {
      try {
        const a = await mod.speechAvailability();
        return { available: a.available, onDevice: a.onDevice };
      } catch {
        return { available: false, onDevice: false };
      }
    },
    async start(language, preferOffline) {
      const p = mod.startSpeech(language, preferOffline);
      pending = p;
      // An immediate rejection (no service, no permission) surfaces here, not at stop().
      await Promise.race([p.then(() => undefined), new Promise<void>((r) => setTimeout(r, 300))]).catch((e: unknown) => {
        pending = null;
        throw Object.assign(new Error(e instanceof Error ? e.message : String(e)), { code: codeOf(e) === "ERR_SPEECH_PERMISSION" ? "permission" : "speech_unavailable" });
      });
    },
    async stop() {
      const p = pending;
      pending = null;
      if (!p) return { text: "", onDevice: false };
      await mod.stopSpeech();
      return p;
    },
    async cancel() {
      pending = null;
      await mod.cancelSpeech().catch(() => undefined);
    },
  };
}
