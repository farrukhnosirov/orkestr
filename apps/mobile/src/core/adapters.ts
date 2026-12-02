/**
 * Platform seams of the mobile core (ADR-0032). The RN app plugs in Expo
 * implementations (src/adapters); tests and the Node acceptance script use the
 * in-memory ones below. Nothing here imports react-native.
 */

/** Small secret storage (expo-secure-store). Keys: `[A-Za-z0-9._-]+`. */
export interface SecureKV {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}

import { p256 } from "@noble/curves/nist.js";

/** The user refused / failed the biometric prompt. */
export class BiometricDeniedError extends Error {
  readonly code = "biometric_denied";
  constructor(message = "biometric authentication denied") {
    super(message);
    this.name = "BiometricDeniedError";
  }
}

/**
 * Biometric-gated secret storage: on device a SecureStore item with
 * `requireAuthentication: true` (Keystore/Keychain enforce the biometric),
 * enrollment check via expo-local-authentication.
 */
export interface BiometricGate {
  /** Hardware present and a biometric is enrolled. */
  available(): Promise<boolean>;
  /** Writes a gated secret (may prompt on iOS). */
  setSecret(key: string, value: string): Promise<void>;
  /** Reads a gated secret behind the biometric prompt; rejects with `BiometricDeniedError`. */
  getSecret(key: string, prompt: string): Promise<string | null>;
  deleteSecret(key: string): Promise<void>;
}

/** A hardware key can no longer be used (biometric enrollment changed, key gone): set it up again. */
export class KeyInvalidatedError extends Error {
  readonly code = "key_invalidated";
  constructor(message = "the hardware key is no longer usable") {
    super(message);
    this.name = "KeyInvalidatedError";
  }
}

export type SecurityLevel = "strongbox" | "tee" | "software" | "unknown";

/**
 * Non-exportable platform keys (Android Keystore via the local `OrkestrNative`
 * module): P-256 generated inside StrongBox/TEE, signatures in DER
 * (`SHA256withECDSA` over the data). The private key never reaches JS.
 */
export interface PlatformKeys {
  /** Hardware-backed key generation is available in this build / on this device. */
  available(): Promise<boolean>;
  /** (Re)creates `alias`; `biometric` binds every use to a BIOMETRIC_STRONG prompt. */
  generate(alias: string, opts: { biometric: boolean }): Promise<{ publicKey: Uint8Array; securityLevel: SecurityLevel }>;
  /** DER signature without user authentication (device key). */
  sign(alias: string, data: Uint8Array): Promise<Uint8Array>;
  /** DER signature behind the biometric prompt; rejects `BiometricDeniedError` / `KeyInvalidatedError`. */
  signWithBiometric(alias: string, data: Uint8Array, prompt: string): Promise<Uint8Array>;
  delete(alias: string): Promise<void>;
}

/** On-device speech recognition (Android SpeechRecognizer). */
export interface SpeechInput {
  /** `onDevice`: an offline recognizer exists (API 33+). */
  availability(): Promise<{ available: boolean; onDevice: boolean }>;
  /** Starts listening; `stop()` ends the utterance and resolves the transcript. */
  start(language: string, preferOffline: boolean): Promise<void>;
  stop(): Promise<{ text: string; onDevice: boolean }>;
  cancel(): Promise<void>;
}

export interface LocalNotification {
  id: string;
  title: string;
  body: string;
  /** Routed on tap (see `routeForNotification`). */
  data: Record<string, string>;
  /** Notification category with action buttons (see `NOTIFICATION_CATEGORIES`). */
  categoryId?: string;
}

export type NativePushToken = { transport: "fcm" | "apns"; token: string };

/** Local notifications + native push token (expo-notifications). */
export interface Notifier {
  requestPermission(): Promise<boolean>;
  show(n: LocalNotification): Promise<void>;
  /** Removes a shown notification (after its action was handled). */
  dismiss?(id: string): Promise<void>;
  /** Native FCM/APNs token, or `null` when this build has no push credentials. */
  nativeToken(): Promise<NativePushToken | null>;
}

export interface Recording {
  base64: string;
  mimeType: string;
}

/** Microphone recorder (expo-audio). */
export interface Recorder {
  start(): Promise<void>;
  stop(): Promise<Recording>;
}

/** Text-to-speech (expo-speech). */
export interface Speaker {
  speak(text: string, language: string): void;
}

// ---------------------------------------------------------------- in-memory

export class MemorySecureKV implements SecureKV {
  readonly data = new Map<string, string>();
  async get(key: string) {
    return this.data.get(key) ?? null;
  }
  async set(key: string, value: string) {
    this.data.set(key, value);
  }
  async delete(key: string) {
    this.data.delete(key);
  }
}

/** Test gate: `allow` decides each prompt; `prompts` counts biometric prompts. */
export class MemoryBiometricGate implements BiometricGate {
  readonly data = new Map<string, string>();
  allow = true;
  enrolled = true;
  prompts = 0;
  async available() {
    return this.enrolled;
  }
  async setSecret(key: string, value: string) {
    this.data.set(key, value);
  }
  async getSecret(key: string, _prompt: string) {
    this.prompts += 1;
    if (!this.allow) throw new BiometricDeniedError();
    return this.data.get(key) ?? null;
  }
  async deleteSecret(key: string) {
    this.data.delete(key);
  }
}

export class MemoryNotifier implements Notifier {
  readonly shown: LocalNotification[] = [];
  readonly dismissed: string[] = [];
  granted = true;
  token: NativePushToken | null = null;
  async requestPermission() {
    return this.granted;
  }
  async show(n: LocalNotification) {
    this.shown.push(n);
  }
  async dismiss(id: string) {
    this.dismissed.push(id);
  }
  async nativeToken() {
    return this.token;
  }
}

export class MemoryRecorder implements Recorder {
  recording = false;
  constructor(public next: Recording = { base64: "", mimeType: "audio/wav" }) {}
  async start() {
    this.recording = true;
  }
  async stop() {
    this.recording = false;
    return this.next;
  }
}

export class MemorySpeaker implements Speaker {
  readonly spoken: { text: string; language: string }[] = [];
  speak(text: string, language: string) {
    this.spoken.push({ text, language });
  }
}

/**
 * Test platform keys: noble P-256 keys that never leave this object, DER
 * signatures, a biometric switch like `MemoryBiometricGate` (`allow`,
 * `prompts`) and `invalidate(alias)` to emulate a changed enrollment.
 */
export class MemoryPlatformKeys implements PlatformKeys {
  readonly keys = new Map<string, { priv: Uint8Array; biometric: boolean }>();
  readonly invalid = new Set<string>();
  supported = true;
  allow = true;
  prompts = 0;
  /** Unbiometric signatures (device key). */
  silentSigns = 0;
  securityLevel: SecurityLevel = "tee";
  async available() {
    return this.supported;
  }
  async generate(alias: string, opts: { biometric: boolean }) {
    if (!this.supported) throw new Error("no Android Keystore in this build");
    const priv = p256.utils.randomSecretKey();
    this.keys.set(alias, { priv, biometric: opts.biometric });
    this.invalid.delete(alias);
    return { publicKey: p256.getPublicKey(priv, false), securityLevel: this.securityLevel };
  }
  private der(alias: string, data: Uint8Array): Uint8Array {
    const k = this.keys.get(alias);
    if (!k || this.invalid.has(alias)) throw new KeyInvalidatedError(`no usable key ${alias}`);
    // Keystore hashes with SHA-256 itself and does not normalise s.
    return p256.sign(data, k.priv, { lowS: false, format: "der" });
  }
  async sign(alias: string, data: Uint8Array) {
    if (this.keys.get(alias)?.biometric) throw new Error(`${alias} needs a biometric prompt`);
    this.silentSigns += 1;
    return this.der(alias, data);
  }
  async signWithBiometric(alias: string, data: Uint8Array, _prompt: string) {
    if (this.invalid.has(alias)) throw new KeyInvalidatedError();
    this.prompts += 1;
    if (!this.allow) throw new BiometricDeniedError();
    return this.der(alias, data);
  }
  async delete(alias: string) {
    this.keys.delete(alias);
  }
  invalidate(alias: string) {
    this.invalid.add(alias);
  }
}

/** Test speech input: `next` is what `stop()` returns. */
export class MemorySpeechInput implements SpeechInput {
  available = true;
  onDevice = false;
  listening = false;
  next = { text: "", onDevice: false };
  readonly starts: { language: string; preferOffline: boolean }[] = [];
  async availability() {
    return { available: this.available, onDevice: this.onDevice };
  }
  async start(language: string, preferOffline: boolean) {
    if (!this.available) throw Object.assign(new Error("no speech recognition"), { code: "speech_unavailable" });
    this.listening = true;
    this.starts.push({ language, preferOffline });
  }
  async stop() {
    this.listening = false;
    return this.next;
  }
  async cancel() {
    this.listening = false;
  }
}
