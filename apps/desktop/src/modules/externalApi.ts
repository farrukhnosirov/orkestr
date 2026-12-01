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
import type { JsonValue } from "@orkestr/protocol";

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
