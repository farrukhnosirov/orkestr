/**
 * `MobileCore`: wires session, key store, connections, step-up and push for
 * one app instance. The RN app builds it with Expo adapters; tests and the
 * acceptance script with the in-memory ones (`createMemoryCore`).
 */
import {
  type DeviceRecord,
  type PairingOffer,
  type PairingSession,
  type RawSocketFactory,
  type StepUp,
  setNativeDeviceKeyResolver,
} from "@orkestr/client";

import {
  type BiometricGate,
  MemoryBiometricGate,
  MemoryNotifier,
  MemorySecureKV,
  type Notifier,
  type PlatformKeys,
  type SecureKV,
} from "./adapters";
import { type StepUpProvider, callWithStepUp } from "./approvals";
import { ConnectionManager, type RemoteClient } from "./connection";
import { type FetchLike, GatewaySession } from "./gatewaySession";
import { type KeyStorage, SecureKVKeyStore, StepUpKeys, platformDeviceSigner } from "./keys";
import { registerStepUpAfterPairing, registerStepUpKey, startPairing } from "./pairing";
import { type NotificationText, PushManager, type PushPrefs } from "./push";

export interface MobileCoreOptions {
  kv: SecureKV;
  gate: BiometricGate;
  notifier: Notifier;
  fetch?: FetchLike;
  rawSocket?: RawSocketFactory;
  platform?: string;
  deviceName?: string;
  keyStorage?: KeyStorage;
  /** Text of the biometric prompt. */
  stepUpPrompt?: string;
  /** Local notification wording (default English). */
  notificationText?: NotificationText;
  /** Android Keystore keys (local `OrkestrNative` module); `null`/absent = software keys. */
  platformKeys?: PlatformKeys | null;
}

/** Outcome of `MobileCore.unpair`: whether the core revoked this device too. */
export type UnpairResult =
  | { revoked: true }
  | { revoked: false; reason: "skipped" | "not_admin" | "failed"; error?: string };

export class MobileCore {
  readonly store: SecureKVKeyStore;
  readonly stepUpKeys: StepUpKeys;
  readonly push: PushManager;
  readonly connections: ConnectionManager;
  session: GatewaySession | null = null;

  constructor(readonly o: MobileCoreOptions) {
    this.store = new SecureKVKeyStore(o.kv);
    this.stepUpKeys = new StepUpKeys(o.kv, o.gate, o.keyStorage ?? "software", o.platformKeys ?? null);
    const platform = o.platformKeys;
    // Device keys made in Keystore are referenced by alias in the record.
    setNativeDeviceKeyResolver(platform ? (ref) => platformDeviceSigner(platform, ref) : null);
    this.push = new PushManager(o.kv, o.notifier, o.notificationText);
    this.connections = new ConnectionManager({
      store: this.store,
      token: () => this.session?.token ?? null,
      ...(o.rawSocket ? { rawSocket: o.rawSocket } : {}),
    });
  }

  /** Restores the stored gateway session (if any). */
  async restore(): Promise<GatewaySession | null> {
    this.session = await GatewaySession.restore(this.o.kv, this.o.fetch);
    return this.session;
  }

  /** Whether the gateway still accepts the stored sign-in; `null` when it cannot be asked (offline). */
  async sessionValid(): Promise<boolean | null> {
    const s = this.session;
    if (!s?.authenticated) return false;
    try {
      return (await s.state()).authenticated;
    } catch (e) {
      return (e as { code?: unknown }).code === "unauthenticated" ? false : null;
    }
  }

  /** Drops an expired sign-in but keeps the gateway URL for the sign-in form. */
  async expireSession(): Promise<void> {
    await this.connections.closeAll();
    await this.session?.logout();
  }

  async login(gatewayUrl: string, totp: string): Promise<GatewaySession> {
    const s = new GatewaySession(gatewayUrl.trim().replace(/\/+$/, ""), { kv: this.o.kv, ...(this.o.fetch ? { fetch: this.o.fetch } : {}) });
    await s.totpLogin(totp);
    this.session = s;
    return s;
  }

  async logout(): Promise<void> {
    await this.connections.closeAll();
    await this.session?.logout();
    this.session = null;
  }

  /** Claims a pairing offer; show `session.sas`, then `completePairing`. */
  pair(offer: PairingOffer): Promise<PairingSession> {
    const fetch = this.session?.fetch() ?? this.o.fetch ?? globalThis.fetch.bind(globalThis);
    return startPairing({
      offer,
      deviceName: this.o.deviceName ?? "Orkestr Mobile",
      platform: this.o.platform ?? "android",
      store: this.store,
      fetch,
      platformKeys: this.o.platformKeys ?? null,
    });
  }

  /**
   * Waits for the desktop's approval, connects and registers the step-up key.
   * Only the approval decides whether pairing worked: once approved the
   * record is stored, so a failed first connection is reported as
   * `stepUpRegistered: false` (set it up later in Settings), not as a
   * pairing failure.
   */
  async completePairing(
    session: PairingSession,
    opts: { intervalMs?: number; signal?: AbortSignal } = {},
  ): Promise<{ record: DeviceRecord; stepUpRegistered: boolean; stepUpError?: string }> {
    const record = await session.waitForApproval(opts);
    let client;
    try {
      client = await this.connections.get(record.coreId);
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      return { record, stepUpRegistered: false, stepUpError: typeof code === "string" ? code : "disconnected" };
    }
    const r = await registerStepUpAfterPairing(client, record, this.stepUpKeys);
    return { record, stepUpRegistered: r.registered, ...(r.error ? { stepUpError: r.error } : {}) };
  }

  /**
   * Saves notification preferences and sends them to every paired core this
   * phone registered native push with (the core filters pushes by them).
   * Resolves with the cores that could not be updated.
   */
  async updatePushPrefs(p: PushPrefs): Promise<string[]> {
    await this.push.setPrefs(p);
    const failed: string[] = [];
    for (const rec of await this.store.list()) {
      if (!(await this.push.isRegistered(rec.coreId))) continue;
      try {
        await this.push.syncPrefs(await this.connections.get(rec.coreId), rec.coreId);
      } catch {
        failed.push(rec.coreId);
      }
    }
    return failed;
  }

  /**
   * Step-up provider for a core (biometric prompt → native assertion). After a
   * successful call made with a legacy software key, the key is replaced by
   * a hardware-backed one (the user just passed the biometric check).
   */
  stepUp(coreId: string): StepUpProvider {
    let usedLegacy = false;
    const provider: StepUpProvider = async (challenge: string): Promise<StepUp> => {
      const rec = await this.store.get(coreId);
      if (!rec) throw new Error(`core ${coreId} is not paired`);
      usedLegacy = await this.stepUpKeys.canUpgrade(coreId);
      return this.stepUpKeys.assert(coreId, rec.deviceId, challenge, this.o.stepUpPrompt ?? "Confirm with biometrics");
    };
    provider.onSuccess = async (client) => {
      if (usedLegacy) await this.upgradeStepUp(coreId, client);
    };
    return provider;
  }

  /** Last step-up key upgrade per core (Settings shows it; tests read it). */
  readonly upgrades = new Map<string, "upgraded" | "failed">();

  /** Replaces a legacy software step-up key by a hardware one; the old key stays if anything fails. */
  async upgradeStepUp(coreId: string, client?: RemoteClient): Promise<boolean> {
    if (!(await this.stepUpKeys.canUpgrade(coreId))) return false;
    try {
      await registerStepUpKey(client ?? (await this.connections.get(coreId)), coreId, this.stepUpKeys);
      this.upgrades.set(coreId, "upgraded");
      return true;
    } catch {
      this.upgrades.set(coreId, "failed");
      return false;
    }
  }

  /**
   * Unpairs a core. With `revoke`, an admin phone first revokes its own
   * device on the core (`devices.revoke`, biometric step-up); other roles
   * cannot (admin-only method), so the result says the computer must revoke
   * it. The local keys are always forgotten.
   */
  async unpair(coreId: string, opts: { revoke?: boolean } = {}): Promise<UnpairResult> {
    let result: UnpairResult = { revoked: false, reason: "skipped" };
    const rec = await this.store.get(coreId);
    if (opts.revoke && rec) {
      if (rec.role !== "admin") {
        result = { revoked: false, reason: "not_admin" };
      } else {
        try {
          const client = await this.connections.get(coreId);
          await callWithStepUp(client, "devices.revoke", { deviceId: rec.deviceId }, this.stepUp(coreId));
          result = { revoked: true };
        } catch (e) {
          const code = (e as { code?: unknown }).code;
          // Revoking itself closes this very session, usually before the
          // response is flushed: confirm by reconnecting (refused if revoked).
          if (code === "disconnected" && (await this.refused(coreId))) {
            result = { revoked: true };
          } else {
            result = { revoked: false, reason: "failed", error: typeof code === "string" ? code : e instanceof Error ? e.message : String(e) };
          }
        }
      }
    }
    await this.connections.disconnect(coreId);
    await this.stepUpKeys.remove(coreId);
    await this.push.forget(coreId);
    if (rec?.nativeKey) await this.o.platformKeys?.delete(rec.nativeKey.alias).catch(() => undefined);
    await this.store.delete(coreId);
    return result;
  }

  /** True when a fresh connection to `coreId` is refused by the core. */
  private async refused(coreId: string): Promise<boolean> {
    await this.connections.disconnect(coreId);
    const attempt = this.connections.get(coreId).then((c) => c.call("remote.status", {}));
    const timeout = new Promise<"timeout">((r) => setTimeout(() => r("timeout"), 8000));
    try {
      await Promise.race([attempt, timeout]); // answered (or hung): not refused
      return false;
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      return code === "unauthorized" || code === "forbidden" || code === "revoked";
    } finally {
      void attempt.catch(() => undefined);
      await this.connections.disconnect(coreId);
    }
  }
}

/** In-memory core for tests / the Node acceptance script. */
export function createMemoryCore(o: Partial<MobileCoreOptions> = {}): MobileCore & {
  o: MobileCoreOptions & { kv: MemorySecureKV; gate: MemoryBiometricGate; notifier: MemoryNotifier };
} {
  const opts = {
    kv: new MemorySecureKV(),
    gate: new MemoryBiometricGate(),
    notifier: new MemoryNotifier(),
    ...o,
  } as MobileCoreOptions & { kv: MemorySecureKV; gate: MemoryBiometricGate; notifier: MemoryNotifier };
  return new MobileCore(opts) as MobileCore & { o: typeof opts };
}
