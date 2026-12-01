/**
 * RPC of external modules (`modules.*`, Orkestr 2.0 stage 4): inspect and
 * install a `.orkm` package, uninstall, start / stop the backend, read its
 * log, invoke a backend handler and make a permission-checked core call on a
 * module's behalf (`modules.call`: the core runs the authoritative
 * `ModuleGrant` check; the UI bridge's `policy.ts` is only the first filter).
 *
 * Manifests and install records travel as JSON values in the protocol; their
 * shapes are the `@orkestr/module-sdk` types generated from the module host.
 */
import { OrkestrError, type OrkestrClient } from "@orkestr/client";
import type { ExternalModuleStatus, LogStream, ModulePreview } from "@orkestr/module-sdk";
import { isEventKind, type JsonValue, TOPIC_GLOBAL } from "@orkestr/protocol";

import { modulesClient, useModulesStore } from "./store";

/** Package checks (signature, unpacking) and backend starts can take a while. */
export const SLOW_MODULE_CALL_MS = 120_000;

/** Methods (one place, so the UI follows the core's names). */
export const MODULE_METHODS = {
  inspect: "modules.inspect",
  install: "modules.install",
  uninstall: "modules.uninstall",
  installed: "modules.installed",
  start: "modules.start",
  stop: "modules.stop",
  logs: "modules.logs",
  invoke: "modules.invoke",
  call: "modules.call",
} as const;

export interface ModuleLogLine {
  stream: LogStream;
  line: string;
}

/** Lines a module log keeps (the core's `MAX_LOG_LINES`). */
export const MAX_MODULE_LOG_LINES = 500;
/** Shortest pause between two live log updates of the UI (ms). */
export const LIVE_LOG_INTERVAL_MS = 250;

/**
 * Follows the live log of `moduleId` (`ModuleLog` events, already batched by
 * the core): new lines reach `onLines` at most every `intervalMs`, with the
 * number of lines the core skipped because the module wrote too fast.
 * Returns the unsubscribe function (a no-op without a client).
 */
export function followModuleLog(
  moduleId: string,
  onLines: (lines: ModuleLogLine[], dropped: number) => void,
  intervalMs = LIVE_LOG_INTERVAL_MS,
): () => void {
  const c = modulesClient();
  if (!c) return () => {};
  let buffer: ModuleLogLine[] = [];
  let dropped = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const flush = () => {
    timer = null;
    if (buffer.length === 0 && dropped === 0) return;
    const lines = buffer;
    const skipped = dropped;
    buffer = [];
    dropped = 0;
    onLines(lines, skipped);
  };
  const off = c.subscribe([TOPIC_GLOBAL], (ev) => {
    if (!isEventKind(ev, "ModuleLog") || ev.payload.moduleId !== moduleId) return;
    for (const l of ev.payload.lines) buffer.push({ stream: l.stream === "stderr" ? "stderr" : "stdout", line: l.line });
    dropped += ev.payload.dropped;
    if (buffer.length > MAX_MODULE_LOG_LINES) {
      dropped += buffer.length - MAX_MODULE_LOG_LINES;
      buffer = buffer.slice(-MAX_MODULE_LOG_LINES);
    }
    timer ??= setTimeout(flush, intervalMs);
  });
  return () => {
    off();
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };
}

function client(): OrkestrClient {
  const c = modulesClient();
  if (!c) throw new OrkestrError("disconnected", "not connected");
  return c;
}

const slow = { timeoutMs: SLOW_MODULE_CALL_MS };
const json = (v: unknown): JsonValue => (v === undefined ? null : (v as JsonValue));

export const modulesApi = {
  /** Reads a package file and returns what the install prompt shows (no changes). */
  inspect: async (path: string): Promise<ModulePreview> => {
    const r = await client().call(MODULE_METHODS.inspect, { path }, slow);
    return r as unknown as ModulePreview;
  },
  /** Installs exactly the inspected package (`acceptedSha256` from the preview). */
  install: async (path: string, acceptedSha256: string): Promise<ExternalModuleStatus> => {
    const r = await client().call(MODULE_METHODS.install, { path, acceptedSha256 }, slow);
    return r.status as unknown as ExternalModuleStatus;
  },
  /** Stops and removes the module with its data; the store gets the new module list. */
  uninstall: async (id: string): Promise<void> => {
    const r = await client().call(MODULE_METHODS.uninstall, { id }, slow);
    useModulesStore.getState().apply(r.modules);
  },
  start: async (id: string): Promise<ExternalModuleStatus> => {
    const r = await client().call(MODULE_METHODS.start, { id }, slow);
    return r.status as unknown as ExternalModuleStatus;
  },
  stop: async (id: string): Promise<ExternalModuleStatus> => {
    const r = await client().call(MODULE_METHODS.stop, { id }, slow);
    return r.status as unknown as ExternalModuleStatus;
  },
  logs: async (id: string): Promise<ModuleLogLine[]> => {
    const r = await client().call(MODULE_METHODS.logs, { id });
    return (r.lines ?? []).map((l) => ({ stream: l.stream === "stderr" ? "stderr" : "stdout", line: l.line }));
  },
  /** Calls a handler of the module's own backend; resolves to the handler's result. */
  invoke: async (moduleId: string, method: string, params: unknown): Promise<unknown> => {
    const r = await client().call(MODULE_METHODS.invoke, { moduleId, method, params: json(params) });
    return r.result;
  },
  /** A core method on the module's behalf (checked against its permissions by the core). */
  call: async (moduleId: string, method: string, params: unknown): Promise<unknown> => {
    const r = await client().call(MODULE_METHODS.call, { moduleId, method, params: json(params ?? {}) });
    return r.result;
  },
};
