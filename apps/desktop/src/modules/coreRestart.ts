/**
 * Restarting a separately running core (`orkestrd`) from Settings → Modules
 * (Orkestr 2.1). The desktop restarts an embedded core by restarting the
 * whole app (`app_restart`); an external core restarts itself on
 * `system.restart` and comes back on the same address with the same token,
 * so the existing client simply reconnects (its reconnect / event replay
 * logic) — every window keeps its connection.
 */
import { OrkestrError, type OrkestrClient } from "@orkestr/client";

/** Steps of a restart, for progress in the UI. */
export type CoreRestartPhase = "restarting" | "reconnecting" | "done";

/** How long the new process may take to answer (graceful stop + start). */
export const CORE_RESTART_TIMEOUT_MS = 120_000;

export interface CoreRestartOptions {
  onPhase?: (phase: CoreRestartPhase) => void;
  timeoutMs?: number;
}

type RestartClient = Pick<OrkestrClient, "call" | "onStateChange">;

/**
 * Asks the core to restart and resolves once the client is connected to the
 * new process (`system.info` reports a new session). Rejects with the core's
 * error (`conflict`: the core runs inside an app and cannot restart itself),
 * when the connection is closed for good, or after `timeoutMs`.
 */
export async function restartExternalCore(client: RestartClient, opts: CoreRestartOptions = {}): Promise<void> {
  const timeoutMs = opts.timeoutMs ?? CORE_RESTART_TIMEOUT_MS;
  const before = await client.call("system.info", {});
  opts.onPhase?.("restarting");
  let stop = () => {};
  // Watch the connection before asking: the old core may drop it right after answering.
  const reconnected = new Promise<void>((resolve, reject) => {
    let dropped = false;
    let off: (() => void) | null = null;
    const timer = setTimeout(() => {
      stop();
      reject(new OrkestrError("disconnected", `the core did not come back within ${Math.round(timeoutMs / 1000)} s`));
    }, timeoutMs);
    stop = () => {
      clearTimeout(timer);
      off?.();
    };
    off = client.onStateChange((state, error) => {
      if (state === "open") {
        if (dropped) {
          stop();
          resolve();
        }
      } else if (state === "closed") {
        stop();
        reject(error ?? new OrkestrError("closed", "the connection to the core was closed"));
      } else {
        dropped = true;
        opts.onPhase?.("reconnecting");
      }
    });
  });
  // Never an unhandled rejection when the restart call itself fails.
  reconnected.catch(() => undefined);
  try {
    await client.call("system.restart", {});
  } catch (e) {
    stop();
    throw e;
  }
  await reconnected;
  const after = await client.call("system.info", {});
  if (after.startedAt === before.startedAt && after.pid === before.pid) {
    throw new OrkestrError("internal", "the core answered but did not restart");
  }
  opts.onPhase?.("done");
}
