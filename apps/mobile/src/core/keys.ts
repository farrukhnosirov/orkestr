/**
 * Device identity on mobile (ADR-0032 / ADR-0038, 2.1 hardware keys):
 * - device key DK (every E2E handshake, no user authentication): with
 *   `PlatformKeys` (Android Keystore) a non-exportable key referenced by
 *   `DeviceRecord.nativeKey`; otherwise (and for pairings made before 2.1) a
 *   raw P-256 key in SecureKV;
 * - step-up key, registered with `devices.registerStepUp` as
 *   `orkestr-native-v1`: with `PlatformKeys` generated inside Keystore
 *   (StrongBox / TEE), bound to BIOMETRIC_STRONG for every signature;
 *   otherwise a software key in the biometric-gated store. Legacy software
 *   keys keep working and are replaced by a hardware key after the next
 *   successful step-up (`MobileCore.upgradeStepUp`). The signature counter
 *   lives in SecureKV and strictly increases.
 */
import {
  type DerSigner,
  type DeviceKeyStore,
  type DeviceRecord,
  type DeviceSigner,
  type NativeDeviceKeyRef,
  type NativeKeyStorage,
  type NativeStepUpRegistration,
  type RawKey,
  type StepUp,
  b64uDecode,
  b64uEncode,
  derToP1363,
  nativeStepUpAssertion,
  nativeStepUpRegistration,
  remoteCrypto,
} from "@orkestr/client";

import { type BiometricGate, BiometricDeniedError, type PlatformKeys, type SecureKV, type SecurityLevel } from "./adapters";

/** SecureStore keys only allow `[A-Za-z0-9._-]`. */
export const kvKey = (...parts: string[]) => parts.map((p) => p.replace(/[^A-Za-z0-9._-]/g, "_")).join(".");

const INDEX = "devices.index";

/** `DeviceKeyStore` over SecureKV: one item per paired core + an index. */
export class SecureKVKeyStore implements DeviceKeyStore {
  constructor(private readonly kv: SecureKV) {}

  private async ids(): Promise<string[]> {
    const raw = await this.kv.get(INDEX);
    try {
      const v = raw ? (JSON.parse(raw) as unknown) : [];
      return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
    } catch {
      return [];
    }
  }

  async get(id: string): Promise<DeviceRecord | undefined> {
    const raw = await this.kv.get(kvKey("device", id));
    return raw ? (JSON.parse(raw) as DeviceRecord) : undefined;
  }

  async list(): Promise<DeviceRecord[]> {
    const out: DeviceRecord[] = [];
    for (const id of await this.ids()) {
      const r = await this.get(id);
      if (r) out.push(r);
    }
    return out;
  }

  async put(rec: DeviceRecord): Promise<void> {
    // Only the raw key is persistable here (CryptoKeyPair is not serialisable).
    const { keyPair: _kp, ...plain } = rec;
    await this.kv.set(kvKey("device", rec.id), JSON.stringify(plain));
    const ids = await this.ids();
    if (!ids.includes(rec.id)) await this.kv.set(INDEX, JSON.stringify([...ids, rec.id]));
  }

  async delete(id: string): Promise<void> {
    await this.kv.delete(kvKey("device", id));
    await this.kv.set(INDEX, JSON.stringify((await this.ids()).filter((x) => x !== id)));
  }
}

/** Fresh exportable device key from the installed provider (noble on device). */
export async function generateRawDeviceKey(): Promise<{ signer: DeviceSigner; rawKey: RawKey }> {
  const { signer, raw } = await remoteCrypto().generateSigner();
  if (!raw) throw new Error("the installed crypto provider cannot export device keys (install nobleCrypto())");
  return { signer, rawKey: raw };
}

/** `DeviceSigner` (P1363, as the E2E handshake expects) over a platform key. */
export function platformDeviceSigner(keys: PlatformKeys, ref: NativeDeviceKeyRef): DeviceSigner {
  return {
    publicKey: b64uDecode(ref.publicKey),
    sign: async (data) => derToP1363(await keys.sign(ref.alias, data)),
  };
}

/**
 * Device key for a new pairing: a non-exportable Keystore key when the
 * platform has one, else a raw key. A failing Keystore falls back to raw.
 */
export async function generateDeviceKey(
  keys: PlatformKeys | null | undefined,
  id: string,
): Promise<{ signer: DeviceSigner; rawKey?: RawKey; nativeKey?: NativeDeviceKeyRef }> {
  if (keys && (await keys.available().catch(() => false))) {
    const alias = kvKey("orkestr", "dk", id);
    try {
      const { publicKey } = await keys.generate(alias, { biometric: false });
      const nativeKey = { alias, publicKey: b64uEncode(publicKey) };
      return { signer: platformDeviceSigner(keys, nativeKey), nativeKey };
    } catch {
      await keys.delete(alias).catch(() => undefined);
    }
  }
  return generateRawDeviceKey();
}

interface StepUpMeta {
  credentialId: string;
  publicKey: string;
  counter: number;
  /** `native`: Keystore key `alias`; absent: legacy software key in the gated store. */
  storage?: "native";
  alias?: string;
  keyStorage?: NativeKeyStorage;
  securityLevel?: SecurityLevel;
}

export type KeyStorage = NativeStepUpRegistration["keyStorage"];

/** What `registerStepUp` sends for a Keystore key of this security level. */
export function keyStorageFor(level: SecurityLevel): NativeKeyStorage {
  if (level === "strongbox") return "android-strongbox";
  if (level === "software") return "android-keystore-software";
  return "android-keystore";
}

/** A step-up key created but not yet registered: `commit()` makes it current, `abort()` drops it. */
export interface PendingStepUp {
  registration: NativeStepUpRegistration;
  /** Registration for cores older than 2.1 (no hardware `keyStorage` values). */
  legacyRegistration: NativeStepUpRegistration;
  commit(): Promise<void>;
  abort(): Promise<void>;
}

/** Biometric step-up credential for one paired core. */
export class StepUpKeys {
  constructor(
    private readonly kv: SecureKV,
    private readonly gate: BiometricGate,
    private readonly keyStorage: KeyStorage = "software",
    private readonly platform: PlatformKeys | null = null,
  ) {}

  private metaKey = (coreId: string) => kvKey("stepup", coreId, "meta");
  private secretKey = (coreId: string) => kvKey("stepup", coreId, "key");

  async meta(coreId: string): Promise<StepUpMeta | null> {
    const raw = await this.kv.get(this.metaKey(coreId));
    return raw ? (JSON.parse(raw) as StepUpMeta) : null;
  }

  /** Whether new step-up keys are generated inside Android Keystore. */
  async hardwareAvailable(): Promise<boolean> {
    return !!this.platform && (await this.platform.available().catch(() => false));
  }

  /** A legacy software key that can be replaced by a hardware one. */
  async canUpgrade(coreId: string): Promise<boolean> {
    const m = await this.meta(coreId);
    return !!m && m.storage !== "native" && (await this.hardwareAvailable());
  }

  /**
   * Creates a new step-up key (hardware when available) without touching the
   * current one; the caller registers `registration` with the core, then
   * `commit()`s (old key removed) or `abort()`s (new key removed).
   */
  async prepare(coreId: string): Promise<PendingStepUp> {
    if (!(await this.gate.available())) throw new BiometricDeniedError("no biometric enrolled on this device");
    const credentialId = b64uEncode(remoteCrypto().randomBytes(16));
    if (await this.hardwareAvailable()) {
      const platform = this.platform as PlatformKeys;
      // A fresh alias per key: the current key stays usable until commit.
      const alias = kvKey("orkestr", "stepup", coreId, b64uEncode(remoteCrypto().randomBytes(6)));
      const { publicKey, securityLevel } = await platform.generate(alias, { biometric: true });
      const keyStorage = keyStorageFor(securityLevel);
      const registration = nativeStepUpRegistration({ publicKey }, keyStorage, credentialId);
      const meta: StepUpMeta = { credentialId, publicKey: registration.publicKey, counter: 0, storage: "native", alias, keyStorage, securityLevel };
      return {
        registration,
        legacyRegistration: { ...registration, keyStorage: keyStorage === "android-keystore-software" ? "software" : "android-keystore-wrapped" },
        commit: async () => {
          const old = await this.meta(coreId);
          await this.kv.set(this.metaKey(coreId), JSON.stringify(meta));
          await this.dropKey(coreId, old);
        },
        abort: () => platform.delete(alias).catch(() => undefined),
      };
    }
    const { signer, raw } = await remoteCrypto().generateSigner();
    if (!raw) throw new Error("the installed crypto provider cannot export step-up keys");
    const registration = nativeStepUpRegistration(signer, this.keyStorage, credentialId);
    return {
      registration,
      legacyRegistration: registration,
      commit: async () => {
        const old = await this.meta(coreId);
        if (old?.storage === "native") await this.dropKey(coreId, old);
        await this.gate.setSecret(this.secretKey(coreId), JSON.stringify(raw));
        const meta: StepUpMeta = { credentialId, publicKey: registration.publicKey, counter: 0 };
        await this.kv.set(this.metaKey(coreId), JSON.stringify(meta));
      },
      abort: async () => undefined,
    };
  }

  /** Creates and commits a key; returns the `devices.registerStepUp` credential (tests, tooling). */
  async create(coreId: string): Promise<NativeStepUpRegistration> {
    const p = await this.prepare(coreId);
    await p.commit();
    return p.registration;
  }

  /**
   * Signs a core challenge behind the biometric prompt. The counter is
   * bumped and persisted BEFORE signing so a crash never reuses a value.
   * Rejects with `BiometricDeniedError` when the user declines and with
   * `KeyInvalidatedError` when the hardware key is gone (set up again).
   */
  async assert(coreId: string, deviceId: string, challenge: string, prompt: string): Promise<StepUp> {
    const meta = await this.meta(coreId);
    if (!meta) throw new Error("no step-up key registered on this device");
    let signer: DeviceSigner | DerSigner;
    if (meta.storage === "native" && meta.alias) {
      if (!this.platform) throw new Error("this build has no Android Keystore module");
      const platform = this.platform;
      const alias = meta.alias;
      signer = { publicKey: b64uDecode(meta.publicKey), signDer: (msg) => platform.signWithBiometric(alias, msg, prompt) as Promise<Uint8Array<ArrayBuffer>> };
    } else {
      const raw = await this.gate.getSecret(this.secretKey(coreId), prompt);
      if (!raw) throw new Error("step-up key is missing from the secure store");
      signer = remoteCrypto().signerFromRaw(JSON.parse(raw) as RawKey);
    }
    const counter = meta.counter + 1;
    await this.kv.set(this.metaKey(coreId), JSON.stringify({ ...meta, counter }));
    return nativeStepUpAssertion({ challenge, deviceId, credentialId: meta.credentialId, counter, signer });
  }

  private async dropKey(coreId: string, m: StepUpMeta | null): Promise<void> {
    if (m?.storage === "native" && m.alias) await this.platform?.delete(m.alias).catch(() => undefined);
    else await this.gate.deleteSecret(this.secretKey(coreId)).catch(() => undefined);
  }

  async remove(coreId: string): Promise<void> {
    const m = await this.meta(coreId);
    await this.kv.delete(this.metaKey(coreId));
    await this.dropKey(coreId, m);
  }
}
