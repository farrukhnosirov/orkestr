/**
 * JS face of the local `OrkestrNative` Expo module (Android only; see
 * android/src/main/java/dev/orkestr/nativekit/OrkestrNativeModule.kt).
 * `null` when the module is not in the build (iOS, web, Jest, old dev clients):
 * callers fall back to the software paths.
 */
import { requireOptionalNativeModule } from "expo";

export type SecurityLevel = "strongbox" | "tee" | "software" | "unknown";

export interface NativeKeyInfo {
  /** Raw SEC1 uncompressed P-256 public key, base64url. */
  publicKey: string;
  securityLevel: SecurityLevel;
}

export interface OrkestrNativeModule {
  keystoreInfo(): { apiLevel: number; strongBox: boolean; biometricStrong: boolean };
  generateKey(alias: string, biometric: boolean): Promise<NativeKeyInfo>;
  keyInfo(alias: string): Promise<NativeKeyInfo | null>;
  deleteKey(alias: string): Promise<void>;
  /** DER signature (base64url) without user authentication. */
  sign(alias: string, data: string): Promise<string>;
  /** DER signature (base64url) behind a BiometricPrompt; rejects `ERR_BIOMETRIC_DENIED` / `ERR_KEY_INVALIDATED`. */
  signWithBiometric(alias: string, data: string, title: string, subtitle: string, cancel: string): Promise<string>;
  cancelBiometric(): Promise<void>;
  speechAvailability(): Promise<{ available: boolean; onDevice: boolean; apiLevel: number }>;
  startSpeech(language: string, preferOffline: boolean): Promise<{ text: string; onDevice: boolean }>;
  stopSpeech(): Promise<void>;
  cancelSpeech(): Promise<void>;
}

export const OrkestrNative: OrkestrNativeModule | null = requireOptionalNativeModule<OrkestrNativeModule>("OrkestrNative");
