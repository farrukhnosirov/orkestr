/**
 * Host side of the external module bridge (`@orkestr/module-sdk/ui`). One
 * bridge per module iframe:
 *
 * - accepts messages only from that iframe's window with the opaque origin
 *   (`"null"`) a frame sandboxed without `allow-same-origin` always has;
 * - answers `call` only for methods the module's manifest permissions allow
 *   ({@link methodViolation} with {@link classifyModuleMethod}): no forbidden
 *   areas, no local-only / admin / step-up methods, Read grants only for
 *   Read-class methods. That is the first filter; an allowed call goes to the
 *   core as `modules.call { moduleId, method, params }`, where the
 *   authoritative `ModuleGrant` check runs (the desktop's own connection is a
 *   Local principal the core would not restrict);
 * - forwards `invoke` to the module's own backend (`modules.invoke`);
 * - forwards events only for granted kinds the page subscribed to, plus
 *   `ModuleEmitted` events of the module's own backend (`modules.emit`);
 * - sends theme tokens and the UI language on `init` and on change.
 */
import type { Event } from "@orkestr/protocol";
import {
  BRIDGE_CHANNEL,
  type BridgeError,
  eventAllowed,
  type HostToModule,
  type MethodClassifier,
  methodViolation,
  type ModuleManifest,
  type ModuleView,
  notificationsAllowed,
  parseModuleMessage,
  type ThemeTokens,
} from "@orkestr/module-sdk";

import { classifyModuleMethod } from "./policy";

/** RPC method the core exposes to call a module backend handler. */
export const INVOKE_METHOD = "modules.invoke";
/** RPC method of a core call on a module's behalf (checked against the module's grant by the core). */
export const CALL_METHOD = "modules.call";
/** Event a module backend emits for its own UI (`modules.emit`); forwarded only to that module's pages. */
export const MODULE_EMITTED_EVENT = "ModuleEmitted";
/** Request to a module backend; never forwarded to pages. */
const MODULE_INVOKE_EVENT = "ModuleInvoke";
/** App-only module traffic (logs, status bar texts of every module); never forwarded to pages. */
const APP_ONLY_EVENTS: ReadonlySet<string> = new Set([MODULE_INVOKE_EVENT, "ModuleLog", "ModuleStatusItem"]);

/** What the bridge needs from the RPC client. */
export interface ModuleBridgeClient {
  call(method: string, params: unknown): Promise<unknown>;
  subscribe(topics: string[], handler: (event: Event) => void): () => void;
}

export interface ModuleNotification {
  moduleId: string;
  title: string;
  body?: string;
}

export interface ModuleBridgeOptions {
  manifest: Pick<ModuleManifest, "id" | "permissions">;
  view: ModuleView;
  locale: () => string;
  theme: () => { theme: ThemeTokens; colorScheme: "dark" | "light" };
  /** The iframe's window (null before load). */
  target: () => Window | null;
  client: ModuleBridgeClient;
  classify?: MethodClassifier;
  onNotify?: (n: ModuleNotification) => void;
  /** Concurrent requests per frame (default 16). */
  maxInFlight?: number;
  /** Active subscriptions per frame (default 16). */
  maxSubscriptions?: number;
  /** Host-side request timeout in ms (default 60 000): frees the slot of a hung call. */
  timeoutMs?: number;
}

export interface ModuleBridge {
  /** `message` listener for the host window. */
  handle(e: MessageEvent): void;
  sendInit(): void;
  sendTheme(): void;
  sendLocale(): void;
  dispose(): void;
}

const INVOKE_NAME = /^[A-Za-z][A-Za-z0-9:._-]{0,63}$/;

/** `modules.call` / `modules.invoke` answer `{ result }` (`ModuleCallResult`): the page gets the inner value. */
export function unwrapModuleResult(r: unknown): unknown {
  return r !== null && typeof r === "object" && !Array.isArray(r) && "result" in r ? (r as { result: unknown }).result : r;
}

function errorOf(e: unknown): BridgeError {
  if (typeof e === "object" && e !== null) {
    const r = e as { code?: unknown; message?: unknown };
    return { code: typeof r.code === "string" ? r.code : "internal", message: typeof r.message === "string" ? r.message : String(e) };
  }
  return { code: "internal", message: String(e) };
}

export function createModuleBridge(opts: ModuleBridgeOptions): ModuleBridge {
  const classify = opts.classify ?? classifyModuleMethod;
  const maxInFlight = opts.maxInFlight ?? 16;
  const maxSubscriptions = opts.maxSubscriptions ?? 16;
  const timeoutMs = opts.timeoutMs ?? 60_000;
  const moduleId = opts.manifest.id;
  const permissions = opts.manifest.permissions;
  const subscriptions = new Map<string, () => void>();
  let inFlight = 0;
  let disposed = false;

  // A sandboxed frame has an opaque origin: "*" is the only target that
  // reaches it. We post to the exact window object, so nothing else gets it.
  const post = (msg: HostToModule) => {
    const target = opts.target();
    if (target && !disposed) target.postMessage(msg, "*");
  };
  const ok = (id: string, result: unknown) => post({ ork: BRIDGE_CHANNEL, type: "result", id, ok: true, result: result ?? null });
  const fail = (id: string, error: BridgeError) => post({ ork: BRIDGE_CHANNEL, type: "result", id, ok: false, error });

  const run = (id: string, work: () => Promise<unknown>) => {
    if (inFlight >= maxInFlight) {
      fail(id, { code: "rateLimited", message: "too many concurrent module requests" });
      return;
    }
    inFlight += 1;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject({ code: "timeout", message: `request timed out after ${timeoutMs} ms` }), timeoutMs);
    });
    Promise.race([work(), timeout])
      .then((r) => ok(id, r))
      .catch((e: unknown) => fail(id, errorOf(e)))
      .finally(() => {
        clearTimeout(timer);
        inFlight -= 1;
      });
  };

  const subscribe = (id: string, kinds: readonly string[]) => {
    // `ModuleEmitted` (events of the module's own backend) needs no permission;
    // `ModuleInvoke` (requests to backends), module logs and status texts are never forwarded.
    const refused = kinds.filter((k) => APP_ONLY_EVENTS.has(k) || (k !== MODULE_EMITTED_EVENT && !eventAllowed(permissions, k)));
    if (refused.length > 0) {
      fail(id, { code: "forbidden", message: `the module has no permission for events: ${refused.join(", ")}` });
      return;
    }
    if (subscriptions.has(id)) {
      fail(id, { code: "conflict", message: `subscription ${id} exists` });
      return;
    }
    if (subscriptions.size >= maxSubscriptions) {
      fail(id, { code: "rateLimited", message: "too many module subscriptions" });
      return;
    }
    const wanted = new Set(kinds);
    const off = opts.client.subscribe(["*"], (ev) => {
      if (!wanted.has(ev.kind)) return;
      // Only this module's own backend events reach its pages.
      const kind: string = ev.kind;
      if (kind === MODULE_EMITTED_EVENT && ((ev as { payload?: { moduleId?: unknown } | null }).payload ?? null)?.moduleId !== moduleId) return;
      post({ ork: BRIDGE_CHANNEL, type: "event", subscription: id, kind: ev.kind, payload: ev.payload });
    });
    subscriptions.set(id, off);
    ok(id, null);
  };

  const bridge: ModuleBridge = {
    handle(e) {
      if (disposed) return;
      const target = opts.target();
      // Source check: only our iframe; origin check: the opaque origin of a
      // frame sandboxed without allow-same-origin.
      if (!target || e.source !== target || e.origin !== "null") return;
      const msg = parseModuleMessage(e.data);
      if (!msg) return;
      switch (msg.type) {
        case "ready":
          bridge.sendInit();
          break;
        case "call": {
          const violation = methodViolation(permissions, msg.method, classify);
          if (violation) fail(msg.id, { code: "forbidden", message: violation });
          else run(msg.id, () => opts.client.call(CALL_METHOD, { moduleId, method: msg.method, params: msg.params ?? {} }).then(unwrapModuleResult));
          break;
        }
        case "invoke":
          if (!INVOKE_NAME.test(msg.method)) fail(msg.id, { code: "bad_request", message: "invalid handler name" });
          else run(msg.id, () => opts.client.call(INVOKE_METHOD, { moduleId, method: msg.method, params: msg.params ?? null }).then(unwrapModuleResult));
          break;
        case "subscribe":
          subscribe(msg.id, msg.kinds);
          break;
        case "unsubscribe":
          subscriptions.get(msg.id)?.();
          subscriptions.delete(msg.id);
          break;
        case "notify":
          if (!notificationsAllowed(permissions) || !opts.onNotify) {
            fail(msg.id, { code: "forbidden", message: "the module has no permission for notifications" });
          } else {
            opts.onNotify({ moduleId, title: msg.title, ...(msg.body === undefined ? {} : { body: msg.body }) });
            ok(msg.id, null);
          }
          break;
      }
    },
    sendInit() {
      const { theme, colorScheme } = opts.theme();
      post({ ork: BRIDGE_CHANNEL, type: "init", moduleId, view: opts.view, theme, colorScheme, locale: opts.locale() });
    },
    sendTheme() {
      const { theme, colorScheme } = opts.theme();
      post({ ork: BRIDGE_CHANNEL, type: "theme", theme, colorScheme });
    },
    sendLocale() {
      post({ ork: BRIDGE_CHANNEL, type: "locale", locale: opts.locale() });
    },
    dispose() {
      disposed = true;
      for (const off of subscriptions.values()) off();
      subscriptions.clear();
    },
  };
  return bridge;
}
