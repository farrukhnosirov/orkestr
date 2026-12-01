/**
 * One E2E `OrkestrClient` per paired core, through the gateway relay
 * (`createRemoteSocketFactory` with the raw device key as `DeviceSigner`;
 * the transport sets `binaryType = "arraybuffer"` on the raw socket).
 */
import {
  type ConnectionState,
  type DeviceKeyStore,
  type DeviceRecord,
  OrkestrClient,
  type RawSocketFactory,
  createRemoteSocketFactory,
  deviceSigner,
  remoteClientUrl,
} from "@orkestr/client";

/** The subset of `OrkestrClient` the app uses (fakes in tests). */
export type RemoteClient = Pick<OrkestrClient, "call" | "subscribe">;

export interface ConnectionOptions {
  store: DeviceKeyStore;
  /** Current gateway bearer (appended as `&token=`). */
  token: () => string | null;
  rawSocket?: RawSocketFactory;
  clientVersion?: string;
  /** Called on each core's connection state change. */
  onState?: (coreId: string, state: ConnectionState, error?: { code: string; message: string }) => void;
  /** Called with the core's handshake refusal (`revoked`, `unknown_device`, …). */
  onHandshakeError?: (coreId: string, code: string) => void;
  /** How long the first connection may take (default 30 s). */
  connectTimeoutMs?: number;
}

/** Builds and connects a client for a device record. */
export async function connectCore(rec: DeviceRecord, o: Omit<ConnectionOptions, "store">): Promise<OrkestrClient> {
  const token = o.token();
  const opts = {
    gatewayUrl: rec.gatewayUrl,
    coreId: rec.coreId,
    deviceId: rec.deviceId,
    deviceKey: await deviceSigner(rec),
    corePubKey: rec.corePubKey,
    ...(token ? { sessionToken: token } : {}),
    ...(o.rawSocket ? { rawSocket: o.rawSocket } : {}),
    onHandshakeError: (code: string) => o.onHandshakeError?.(rec.coreId, code),
  };
  const client = new OrkestrClient(remoteClientUrl(opts), "remote", {
    webSocket: createRemoteSocketFactory(opts),
    clientInfo: { kind: "mobile", version: o.clientVersion ?? "0.1.0" },
  });
  client.onStateChange((s, e) => o.onState?.(rec.coreId, s, e ? { code: e.code, message: e.message } : undefined));
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    // `connect()` keeps retrying an offline computer; give up so the UI can offer Retry.
    await Promise.race([
      client.connect(),
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(Object.assign(new Error("connect timed out"), { code: "timeout" })), o.connectTimeoutMs ?? 30_000);
      }),
    ]);
  } catch (e) {
    client.close();
    throw e;
  } finally {
    clearTimeout(timer);
  }
  return client;
}

/** Handshake refusals that mean "this phone is no longer accepted by the core". */
export const REFUSED_CODES: ReadonlySet<string> = new Set(["revoked", "unknown_device"]);

export class ConnectionManager {
  private readonly clients = new Map<string, Promise<OrkestrClient>>();
  /** Last handshake refusal per core (cleared by a successful connection). */
  private readonly refusals = new Map<string, string>();

  constructor(private readonly o: ConnectionOptions) {}

  /** The (cached) connected client for `coreId`; a client closed for good is replaced on the next call. */
  get(coreId: string): Promise<OrkestrClient> {
    let p = this.clients.get(coreId);
    if (!p) {
      const created: Promise<OrkestrClient> = (async () => {
        const rec = await this.o.store.get(coreId);
        if (!rec) throw Object.assign(new Error(`core ${coreId} is not paired on this device`), { code: "not_found" });
        this.refusals.delete(coreId);
        try {
          return await connectCore(rec, {
            ...this.o,
            onState: (id, state, error) => {
              // A fatal close (refused device, bad token) never reconnects: drop it from the cache.
              if (state === "closed" && this.clients.get(id) === created) this.clients.delete(id);
              if (state === "open") this.refusals.delete(id);
              this.o.onState?.(id, state, error);
            },
            onHandshakeError: (id, code) => {
              this.refusals.set(id, code);
              this.o.onHandshakeError?.(id, code);
            },
          });
        } catch (e) {
          // Report the core's own reason (`revoked`, `unknown_device`) instead of a bare `unauthorized`.
          const refusal = this.refusals.get(coreId);
          if (refusal && REFUSED_CODES.has(refusal)) throw Object.assign(new Error(refusal), { code: refusal });
          throw e;
        }
      })();
      p = created;
      created.catch(() => {
        if (this.clients.get(coreId) === created) this.clients.delete(coreId);
      });
      this.clients.set(coreId, created);
    }
    return p;
  }

  has(coreId: string): boolean {
    return this.clients.has(coreId);
  }

  /** The core's last handshake refusal (`revoked`, `unknown_device`, …), if any. */
  refusal(coreId: string): string | null {
    return this.refusals.get(coreId) ?? null;
  }

  async disconnect(coreId: string): Promise<void> {
    const p = this.clients.get(coreId);
    this.clients.delete(coreId);
    if (p) (await p.catch(() => null))?.close();
  }

  async closeAll(): Promise<void> {
    await Promise.all([...this.clients.keys()].map((id) => this.disconnect(id)));
  }
}
