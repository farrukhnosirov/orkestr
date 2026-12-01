/**
 * Waiting for the other side of a pairing (remote devices, worker nodes):
 * polls `devices.list` until the code is claimed (SAS appears) — and stops
 * when the code expires instead of polling forever.
 */
import { useEffect, useState } from "react";

import { getClient } from "../../core/client";

export const PAIRING_POLL_MS = 1500;
const MAX_TIMER_MS = 2_147_483_647;

export interface PairingClaim {
  sas: string;
  deviceName: string;
}

/** Milliseconds until `expiresAt` (0 when passed or unparsable). */
export function msUntil(expiresAt: string, now = Date.now()): number {
  const at = Date.parse(expiresAt);
  return Number.isFinite(at) ? Math.max(0, at - now) : 0;
}

/**
 * Polls while `pairingId` is open and unclaimed; `onClaim` receives the SAS.
 * Returns whether the code has expired (polling stopped).
 */
export function usePairingPoll(
  pairingId: string | null,
  claimed: boolean,
  expiresAt: string | null,
  onClaim: (pairingId: string, claim: PairingClaim) => void,
): boolean {
  const [expiredId, setExpiredId] = useState<string | null>(null);

  useEffect(() => {
    if (!pairingId || !expiresAt) return;
    const left = msUntil(expiresAt);
    if (left === 0) {
      setExpiredId(pairingId);
      return;
    }
    // Timers overflow past ~24.8 days: clamp, and only expire when it is really due.
    const timer = setTimeout(() => {
      if (msUntil(expiresAt) === 0) setExpiredId(pairingId);
    }, Math.min(left + 50, MAX_TIMER_MS));
    return () => clearTimeout(timer);
  }, [pairingId, expiresAt]);

  const expired = pairingId !== null && expiredId === pairingId;

  useEffect(() => {
    if (!pairingId || claimed || expired) return;
    let stopped = false;
    const poll = async () => {
      try {
        const list = await getClient().call("devices.list", {});
        const p = list.pending.find((x) => x.pairingId === pairingId);
        if (!stopped && p) onClaim(pairingId, { sas: p.sas, deviceName: p.deviceName });
      } catch {
        // transient: keep polling until the code expires or the panel closes
      }
    };
    void poll();
    const timer = setInterval(() => void poll(), PAIRING_POLL_MS);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
    // `onClaim` is a setter wrapper: a new identity each render must not restart polling.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pairingId, claimed, expired]);

  return expired;
}
