import type { Event } from "@orkestr/protocol";

function tsOf(ev: Event): number {
  const n = Date.parse(ev.ts);
  return Number.isNaN(n) ? 0 : n;
}

/**
 * Merges `incoming` into the already ordered `prev` list: dedupes by id and
 * keeps the list in ascending core `seq` order, whatever order events arrived
 * in (live events can arrive before the history page that precedes them).
 * Local events without a core sequence (`seq === 0`) keep their place by
 * timestamp: each goes after the last sequenced event that is not newer.
 * Only the newest `max` events are kept.
 */
export function mergeEvents(prev: Event[], incoming: Event[], max: number): Event[] {
  if (incoming.length === 0) return prev;
  // Fast path (the live case): strictly newer sequenced events in order —
  // nothing to dedupe or sort, just append and cap.
  const lastSeq = prev.length > 0 ? (prev[prev.length - 1]?.seq ?? 0) : 0;
  if (lastSeq > 0 || prev.length === 0) {
    let ordered = true;
    let seq = lastSeq;
    for (const ev of incoming) {
      if (ev.seq <= seq) {
        ordered = false;
        break;
      }
      seq = ev.seq;
    }
    if (ordered) {
      const out = prev.concat(incoming);
      return out.length > max ? out.slice(out.length - max) : out;
    }
  }
  const seen = new Set<string>();
  const all: Event[] = [];
  for (const ev of [...prev, ...incoming]) {
    if (seen.has(ev.id)) continue;
    seen.add(ev.id);
    all.push(ev);
  }
  const sequenced = all.filter((e) => e.seq > 0).sort((a, b) => a.seq - b.seq);
  const local = all.filter((e) => e.seq <= 0);
  let merged: Event[];
  if (local.length === 0) {
    merged = sequenced;
  } else {
    // Stable by timestamp, then by original order (Array.prototype.sort is stable).
    local.sort((a, b) => tsOf(a) - tsOf(b));
    merged = [];
    let li = 0;
    for (const ev of sequenced) {
      const t = tsOf(ev);
      while (li < local.length && tsOf(local[li]!) < t) merged.push(local[li++]!);
      merged.push(ev);
    }
    while (li < local.length) merged.push(local[li++]!);
  }
  return merged.length > max ? merged.slice(merged.length - max) : merged;
}

/**
 * High-volume, ephemeral streams that would flood the journal (one event per
 * token / cursor move / progress tick) and have their own live views: node
 * heartbeats, terminal bytes, LSP traffic, install and job progress, the
 * Claude Code / Codex wire streams, the computer cursor, and the token
 * deltas of Manager / agent / Jarvis replies (the finished message is
 * recorded separately, e.g. `ManagerMessageAdded`).
 */
const NOISE: ReadonlySet<string> = new Set([
  "NodeStatus",
  "TerminalOutput",
  "LspMessage",
  "ExtensionInstallProgress",
  "ClaudeCodeEvent",
  "CodexEvent",
  "ComputerCursor",
  "JobProgress",
]);

const DELTAS: ReadonlySet<string> = new Set(["ManagerMessage", "AgentMessage", "JarvisMessage"]);

/** True for events the journal skips (see `NOISE`); a delta stream keeps only its final event. */
export function isJournalNoise(ev: Event): boolean {
  if (NOISE.has(ev.kind)) return true;
  if (DELTAS.has(ev.kind)) {
    const done = (ev.payload as { done?: unknown } | null)?.done;
    return done !== true;
  }
  return false;
}
