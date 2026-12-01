/**
 * Message protocol between a module page (inside `<iframe sandbox="allow-scripts">`,
 * opaque origin, no Tauri, no network) and the Orkestr host window. The
 * only channel is `postMessage`; every message carries `ork: "module/1"`.
 *
 * The host answers `call` only for methods the module's manifest permissions
 * allow (and the core checks again), forwards `subscribe`d events only for
 * granted kinds, and sends theme tokens / language on `init` and on change.
 */

/** Channel marker + protocol version of every message. */
export const BRIDGE_CHANNEL = "module/1";

/** Theme tokens: `--ok-*` CSS variable names without the prefix → value. */
export type ThemeTokens = Record<string, string>;

/** Which contribution the page was opened for. */
export interface ModuleView {
  kind: "panel" | "settings";
  id: string;
}

/** A bridge error (`code` follows the core's RPC error codes plus `forbidden`, `timeout`, `disposed`). */
export interface BridgeError {
  code: string;
  message: string;
}

/** Messages the host sends to the module page. */
export type HostToModule =
  | {
      ork: typeof BRIDGE_CHANNEL;
      type: "init";
      moduleId: string;
      view: ModuleView;
      theme: ThemeTokens;
      colorScheme: "dark" | "light";
      locale: string;
    }
  | { ork: typeof BRIDGE_CHANNEL; type: "result"; id: string; ok: true; result: unknown }
  | { ork: typeof BRIDGE_CHANNEL; type: "result"; id: string; ok: false; error: BridgeError }
  | { ork: typeof BRIDGE_CHANNEL; type: "event"; subscription: string; kind: string; payload: unknown }
  | { ork: typeof BRIDGE_CHANNEL; type: "theme"; theme: ThemeTokens; colorScheme: "dark" | "light" }
  | { ork: typeof BRIDGE_CHANNEL; type: "locale"; locale: string };

/** Messages the module page sends to the host. */
export type ModuleToHost =
  | { ork: typeof BRIDGE_CHANNEL; type: "ready" }
  /** Core RPC call (permission-checked). */
  | { ork: typeof BRIDGE_CHANNEL; type: "call"; id: string; method: string; params: unknown }
  /** Call into the module's own backend (`modules.invoke` in the core). */
  | { ork: typeof BRIDGE_CHANNEL; type: "invoke"; id: string; method: string; params: unknown }
  /** Subscribe to core event kinds; `id` becomes the subscription id. */
  | { ork: typeof BRIDGE_CHANNEL; type: "subscribe"; id: string; kinds: string[] }
  | { ork: typeof BRIDGE_CHANNEL; type: "unsubscribe"; id: string }
  /** In-app notification (needs the `notifications` permission). */
  | { ork: typeof BRIDGE_CHANNEL; type: "notify"; id: string; title: string; body?: string };

export type HostInit = Extract<HostToModule, { type: "init" }>;

const MAX_ID = 64;
const MAX_METHOD = 129;
const MAX_KINDS = 64;
const MAX_TEXT = 1000;

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function isId(v: unknown): v is string {
  return typeof v === "string" && v.length > 0 && v.length <= MAX_ID;
}

function isTheme(v: unknown): v is ThemeTokens {
  return isRecord(v) && Object.values(v).every((x) => typeof x === "string");
}

/** Narrows an untrusted message from the module page (shape + size checks only). */
export function parseModuleMessage(data: unknown): ModuleToHost | null {
  if (!isRecord(data) || data["ork"] !== BRIDGE_CHANNEL) return null;
  const ork = BRIDGE_CHANNEL;
  switch (data["type"]) {
    case "ready":
      return { ork, type: "ready" };
    case "call":
    case "invoke": {
      const { id, method } = data;
      if (!isId(id) || typeof method !== "string" || method.length === 0 || method.length > MAX_METHOD) return null;
      return { ork, type: data["type"], id, method, params: data["params"] ?? {} };
    }
    case "subscribe": {
      const { id, kinds } = data;
      if (!isId(id) || !Array.isArray(kinds) || kinds.length > MAX_KINDS) return null;
      if (!kinds.every((k): k is string => typeof k === "string" && k.length > 0 && k.length <= 64)) return null;
      return { ork, type: "subscribe", id, kinds };
    }
    case "unsubscribe":
      return isId(data["id"]) ? { ork, type: "unsubscribe", id: data["id"] } : null;
    case "notify": {
      const { id, title, body } = data;
      if (!isId(id) || typeof title !== "string" || title.length === 0 || title.length > MAX_TEXT) return null;
      if (body !== undefined && (typeof body !== "string" || body.length > MAX_TEXT)) return null;
      return body === undefined ? { ork, type: "notify", id, title } : { ork, type: "notify", id, title, body };
    }
    default:
      return null;
  }
}

/** Narrows an untrusted message from the host (shape checks only). */
export function parseHostMessage(data: unknown): HostToModule | null {
  if (!isRecord(data) || data["ork"] !== BRIDGE_CHANNEL) return null;
  switch (data["type"]) {
    case "init":
      return typeof data["moduleId"] === "string" &&
        isRecord(data["view"]) &&
        isTheme(data["theme"]) &&
        typeof data["locale"] === "string"
        ? (data as HostToModule)
        : null;
    case "result":
      return isId(data["id"]) && typeof data["ok"] === "boolean" && (data["ok"] || isRecord(data["error"]))
        ? (data as HostToModule)
        : null;
    case "event":
      return isId(data["subscription"]) && typeof data["kind"] === "string" ? (data as HostToModule) : null;
    case "theme":
      return isTheme(data["theme"]) ? (data as HostToModule) : null;
    case "locale":
      return typeof data["locale"] === "string" ? (data as HostToModule) : null;
    default:
      return null;
  }
}
