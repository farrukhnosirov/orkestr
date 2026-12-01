/**
 * `@orkestr/module-sdk/backend` — the client of a module's backend process.
 *
 * Orkestr starts the backend with `ORKESTR_MODULE_URL` (core WebSocket RPC),
 * `ORKESTR_MODULE_TOKEN` (scoped to the manifest permissions; a new token on
 * every start), `ORKESTR_MODULE_ID` and `ORKESTR_MODULE_DATA_DIR` (writable,
 * kept across updates). The process may be killed at any time (stop, update,
 * uninstall, emergency stop) and is restarted after a crash; three crashes in
 * a row quarantine the module.
 *
 * ```ts
 * import { connectModuleBackend } from "@orkestr/module-sdk/backend";
 *
 * const mod = await connectModuleBackend();
 * mod.handle("greet", async ({ name }) => `Hello, ${name}!`);
 * const { projects } = await mod.client.call("projects.list", {});
 * ```
 *
 * Handlers answer `invoke` calls from the module's own UI (and its commands:
 * `command:<id>`). The core delivers them to this connection only, as
 * `ModuleInvoke` events, and takes the answer through `modules.respond`.
 */
import { type ClientOptions, OrkestrClient } from "@orkestr/client";
import type { Event, MethodName } from "@orkestr/protocol";

/** Env variable names set by the core. */
export const MODULE_ENV = {
  url: "ORKESTR_MODULE_URL",
  token: "ORKESTR_MODULE_TOKEN",
  id: "ORKESTR_MODULE_ID",
  dataDir: "ORKESTR_MODULE_DATA_DIR",
} as const;

/** Event kind of an invoke request (wave 2 core contract). */
export const INVOKE_EVENT = "ModuleInvoke";
/** Method answering an invoke request. */
export const RESPOND_METHOD = "modules.respond";
/** Method writing a line into the module log. */
export const LOG_METHOD = "modules.log";
/** Method updating one of the module's status bar items. */
export const STATUS_ITEM_METHOD = "modules.statusItem";

/** Text shown in the app: one string, or per language (`{ en, ru }`; `en` is the fallback). */
export type ModuleText = string | Record<string, string>;

/** Live change of a `contributes.statusBar` item (absent fields stay as they are). */
export interface StatusItemUpdate {
  /** New text (max 120 characters per language). */
  text?: ModuleText;
  /** New tooltip (`""` removes it; max 500 characters). */
  tooltip?: ModuleText;
}

/** Payload of a `ModuleInvoke` event. */
export interface InvokeRequest {
  moduleId: string;
  requestId: string;
  method: string;
  params: unknown;
}

/** Handler of one invoke method; `params` is untrusted JSON from the module UI. */
export type InvokeHandler = (params: any, request: InvokeRequest) => unknown;

export interface ModuleEnv {
  url: string;
  token: string;
  moduleId: string;
  dataDir: string | null;
}

/** Reads the module environment (throws when not started by Orkestr). */
export function readModuleEnv(env: Record<string, string | undefined> = processEnv()): ModuleEnv {
  const url = env[MODULE_ENV.url];
  const token = env[MODULE_ENV.token];
  const moduleId = env[MODULE_ENV.id];
  if (!url || !token || !moduleId) {
    throw new Error(
      `${MODULE_ENV.url}, ${MODULE_ENV.token} and ${MODULE_ENV.id} are not set: the backend must be started by Orkestr`,
    );
  }
  return { url, token, moduleId, dataDir: env[MODULE_ENV.dataDir] || null };
}

function processEnv(): Record<string, string | undefined> {
  return (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env ?? {};
}

export interface BackendOptions {
  /** Defaults to {@link readModuleEnv}. */
  env?: ModuleEnv;
  /** Passed to the RPC client (test seam: `webSocket`). */
  client?: ClientOptions;
}

/** A connected module backend. */
export interface ModuleBackend {
  readonly moduleId: string;
  readonly dataDir: string | null;
  /** Typed RPC client (calls are limited to the module's permissions by the core). */
  readonly client: OrkestrClient;
  /** Registers the handler of `method` (replaces an earlier one). */
  handle(method: string, handler: InvokeHandler): () => void;
  /** Writes a line into the module log shown in Settings → Modules. */
  log(level: "info" | "warn" | "error", message: string): Promise<void>;
  /**
   * Changes the text / tooltip of a status bar item declared in the manifest
   * (`contributes.statusBar[].id`); the app shows it at once. The app goes
   * back to the manifest texts when the backend stops.
   */
  setStatusItem(id: string, update: StatusItemUpdate): Promise<void>;
  /** Closes the connection. */
  close(): void;
}

function errorOf(e: unknown): { code: string; message: string } {
  if (typeof e === "object" && e !== null) {
    const r = e as { code?: unknown; message?: unknown };
    return {
      code: typeof r.code === "string" ? r.code : "internal",
      message: typeof r.message === "string" ? r.message : String(e),
    };
  }
  return { code: "internal", message: String(e) };
}

/** Parses a `ModuleInvoke` event for `moduleId` (null for anything else). */
export function parseInvoke(event: Event, moduleId: string): InvokeRequest | null {
  if ((event.kind as string) !== INVOKE_EVENT) return null;
  const p = event.payload as unknown as Partial<InvokeRequest> | null;
  if (!p || p.moduleId !== moduleId || typeof p.requestId !== "string" || typeof p.method !== "string") return null;
  return { moduleId, requestId: p.requestId, method: p.method, params: p.params ?? {} };
}

/** Connects to the core with the module token and starts serving handlers. */
export async function connectModuleBackend(opts: BackendOptions = {}): Promise<ModuleBackend> {
  const env = opts.env ?? readModuleEnv();
  const client = await OrkestrClient.connect(env.url, env.token, {
    clientInfo: { kind: "module", version: env.moduleId },
    // `events.replay` is not part of a module grant; the core filters live
    // events by the module's `events` permissions instead.
    replayOnReconnect: false,
    ...opts.client,
  });
  const handlers = new Map<string, InvokeHandler>();
  // Untyped access for the module self-service methods (not in the public Methods map).
  const raw = (method: string, params: unknown) => client.call(method as MethodName, params as never);

  const respond = (requestId: string, body: { result: unknown } | { error: { code: string; message: string } }) =>
    raw(RESPOND_METHOD, { requestId, ...body }).catch(() => {
      // The UI may be gone; nothing to do.
    });

  const onEvent = (event: Event) => {
    const req = parseInvoke(event, env.moduleId);
    if (!req) return;
    const handler = handlers.get(req.method);
    if (!handler) {
      void respond(req.requestId, { error: { code: "not_found", message: `no handler for "${req.method}"` } });
      return;
    }
    Promise.resolve()
      .then(() => handler(req.params, req))
      .then(
        (result) => respond(req.requestId, { result: result ?? null }),
        (e: unknown) => respond(req.requestId, { error: errorOf(e) }),
      );
  };
  const unsubscribe = client.subscribe(["global"], onEvent);

  return {
    moduleId: env.moduleId,
    dataDir: env.dataDir,
    client,
    handle(method, handler) {
      handlers.set(method, handler);
      return () => {
        if (handlers.get(method) === handler) handlers.delete(method);
      };
    },
    async log(level, message) {
      await raw(LOG_METHOD, { level, message });
    },
    async setStatusItem(id, update) {
      await raw(STATUS_ITEM_METHOD, { id, ...update });
    },
    close() {
      unsubscribe();
      client.close();
    },
  };
}
