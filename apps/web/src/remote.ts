/** Remote core connection (E2E through the gateway) and step-up retry. */
import {
  type DeviceRecord,
  deviceSigner,
  OrkestrClient,
  type StepUp,
  createRemoteSocketFactory,
  remoteClientUrl,
  stepUpChallenge,
} from "@orkestr/client";
import type { MethodName, ParamsOf, ResultOf } from "@orkestr/protocol";

/**
 * The subset of `OrkestrClient` the web UI uses (fakes in tests). Fakes may
 * omit `onStateChange`; the real client reports reconnects and fatal closes.
 */
export type RemoteClient = Pick<OrkestrClient, "call" | "subscribe" | "close"> &
  Partial<Pick<OrkestrClient, "onStateChange">>;

export interface ConnectHooks {
  /** The core's handshake refusal (`revoked`, `unknown_device`, …) or a local E2E reason. */
  onHandshakeError?: (code: string) => void;
}

/** Handshake codes that mean "this device is no longer accepted by the core". */
export const REFUSED_CODES = new Set(["revoked", "unknown_device", "unauthorized"]);

/** How long the first connection may take before the UI offers Retry. */
const CONNECT_TIMEOUT_MS = 30_000;

export async function connectRemote(rec: DeviceRecord, sessionToken?: string, hooks: ConnectHooks = {}): Promise<OrkestrClient> {
  let refusal: string | null = null;
  const opts = {
    gatewayUrl: rec.gatewayUrl,
    coreId: rec.coreId,
    deviceId: rec.deviceId,
    deviceKey: rec.keyPair ?? (await deviceSigner(rec)),
    corePubKey: rec.corePubKey,
    ...(sessionToken ? { sessionToken } : {}),
    onHandshakeError: (code: string) => {
      refusal = code;
      hooks.onHandshakeError?.(code);
    },
  };
  const client = new OrkestrClient(remoteClientUrl(opts), "remote", {
    webSocket: createRemoteSocketFactory(opts),
    clientInfo: { kind: "web", version: "0.1.0" },
  });
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    // `connect()` keeps retrying a core that is offline; give up after a while
    // so the user gets "could not reach your core" with Retry instead of an endless spinner.
    await Promise.race([
      client.connect(),
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(Object.assign(new Error("connect timed out"), { code: "timeout" })), CONNECT_TIMEOUT_MS);
      }),
    ]);
  } catch (e) {
    client.close();
    // Surface the core's own reason (`revoked`, …) instead of a bare `unauthorized`.
    if (refusal && REFUSED_CODES.has(refusal)) throw Object.assign(new Error(refusal), { code: refusal });
    throw e;
  } finally {
    clearTimeout(timer);
  }
  return client;
}

/**
 * Calls `method`; when the core answers `forbidden{stepUpRequired, challenge}`
 * obtains a WebAuthn assertion for that challenge and retries once with
 * `params.stepUp`.
 */
export async function callWithStepUp<M extends MethodName>(
  client: RemoteClient,
  method: M,
  params: ParamsOf<M>,
  stepUp: (challenge: string) => Promise<StepUp>,
): Promise<ResultOf<M>> {
  try {
    return await client.call(method, params);
  } catch (e) {
    const challenge = stepUpChallenge(e);
    if (!challenge) throw e;
    const assertion = await stepUp(challenge);
    return client.call(method, { ...(params as object), stepUp: assertion } as ParamsOf<M>);
  }
}

/** Error code of an RPC/gateway failure, for `t("errors.<code>")`. */
export function errorCode(e: unknown): string {
  const c = (e as { code?: unknown } | null)?.code;
  return typeof c === "string" ? c : "internal";
}
