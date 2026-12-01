/**
 * `@orkestr/module-sdk/ui` — runs inside a module page (sandboxed iframe).
 *
 * ```ts
 * import { connectModuleUi } from "@orkestr/module-sdk/ui";
 *
 * const ork = await connectModuleUi();
 * const { projects } = await ork.call("projects.list", {});
 * const off = await ork.subscribe(["TaskCompleted"], (kind, payload) => refresh());
 * const greeting = await ork.invoke<string>("greet", { name: "Ada" }); // own backend
 * ```
 *
 * Theme tokens are applied as `--ok-*` CSS variables on `<html>` (plus
 * `color-scheme` and `data-theme`), and the page language as `<html lang>`.
 */
import type { MethodName, ParamsOf, ResultOf } from "@orkestr/protocol";

import {
  BRIDGE_CHANNEL,
  type BridgeError,
  type HostInit,
  type ModuleToHost,
  type ModuleView,
  parseHostMessage,
  type ThemeTokens,
} from "./bridge";

export type { BridgeError, ModuleView, ThemeTokens } from "./bridge";

/** Default call timeout. */
export const DEFAULT_CALL_TIMEOUT_MS = 30_000;
/** Default wait for the host's `init`. */
export const DEFAULT_INIT_TIMEOUT_MS = 10_000;

/** Error of a refused / failed / timed out bridge request. */
export class ModuleBridgeError extends Error {
  readonly code: string;
  constructor(error: BridgeError) {
    super(error.message);
    this.name = "ModuleBridgeError";
    this.code = error.code;
  }
}

/** Where the SDK talks to (defaults: `window`, `window.parent`, `document.documentElement`). */
export interface UiEnvironment {
  self: Pick<Window, "addEventListener" | "removeEventListener">;
  host: Pick<Window, "postMessage">;
  root?: HTMLElement | undefined;
}

export interface ConnectOptions {
  /** Call timeout in ms (default 30 000). */
  timeoutMs?: number;
  /** How long to wait for `init` (default 10 000). */
  initTimeoutMs?: number;
  /** Apply theme tokens / language to the document (default true). */
  applyTheme?: boolean;
  /** Test seam. */
  env?: UiEnvironment;
}

export type EventCallback = (kind: string, payload: unknown) => void;

export interface CallOptions {
  timeoutMs?: number;
}

/** A connected module page. */
export interface ModuleUiHandle {
  readonly moduleId: string;
  readonly view: ModuleView;
  readonly locale: string;
  readonly theme: ThemeTokens;
  readonly colorScheme: "dark" | "light";
  /** Core RPC call (only methods the manifest permissions allow). */
  call<M extends MethodName>(method: M, params: ParamsOf<M>, opts?: CallOptions): Promise<ResultOf<M>>;
  /** Calls a handler registered by the module's own backend. */
  invoke<T = unknown>(method: string, params?: unknown, opts?: CallOptions): Promise<T>;
  /** Subscribes to granted core event kinds; resolves to an unsubscribe function. */
  subscribe(kinds: string[], callback: EventCallback): Promise<() => void>;
  /** Shows an in-app notification (needs the `notifications` permission). */
  notify(title: string, body?: string): Promise<void>;
  onThemeChange(cb: (theme: ThemeTokens, colorScheme: "dark" | "light") => void): () => void;
  onLocaleChange(cb: (locale: string) => void): () => void;
  /** Detaches listeners and rejects pending requests. */
  dispose(): void;
}

/** Applies theme tokens as `--ok-<name>` CSS variables. */
export function applyTheme(root: HTMLElement | undefined, theme: ThemeTokens, colorScheme: "dark" | "light"): void {
  if (!root) return;
  for (const [name, value] of Object.entries(theme)) {
    if (/^[a-z0-9-]{1,64}$/.test(name) && typeof value === "string" && value.length <= 512) {
      root.style.setProperty(`--ok-${name}`, value);
    }
  }
  root.style.setProperty("color-scheme", colorScheme);
  root.dataset["theme"] = colorScheme;
}

interface Pending {
  resolve: (v: unknown) => void;
  reject: (e: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

function defaultEnv(): UiEnvironment {
  return { self: window, host: window.parent, root: document.documentElement };
}

/** Connects the page to its host frame and waits for `init`. */
export function connectModuleUi(opts: ConnectOptions = {}): Promise<ModuleUiHandle> {
  const env = opts.env ?? defaultEnv();
  const timeoutMs = opts.timeoutMs ?? DEFAULT_CALL_TIMEOUT_MS;
  const apply = opts.applyTheme !== false;
  const pending = new Map<string, Pending>();
  const subscriptions = new Map<string, EventCallback>();
  const themeListeners = new Set<(theme: ThemeTokens, scheme: "dark" | "light") => void>();
  const localeListeners = new Set<(locale: string) => void>();
  let seq = 0;
  let disposed = false;
  let init: HostInit | null = null;
  let state = { theme: {} as ThemeTokens, colorScheme: "dark" as "dark" | "light", locale: "en" };

  // The host window is the app origin; our own origin is opaque, so "*" is
  // the only target that reaches it. We post to the exact parent window.
  const post = (msg: ModuleToHost) => {
    if (!disposed) env.host.postMessage(msg, "*");
  };

  const request = <T>(build: (id: string) => ModuleToHost, label: string, ms = timeoutMs): Promise<T> => {
    if (disposed) return Promise.reject(new ModuleBridgeError({ code: "disposed", message: "module bridge disposed" }));
    seq += 1;
    const id = `r${seq}`;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new ModuleBridgeError({ code: "timeout", message: `${label} timed out after ${ms} ms` }));
      }, ms);
      pending.set(id, { resolve: resolve as (v: unknown) => void, reject, timer });
      post(build(id));
    });
  };

  return new Promise<ModuleUiHandle>((resolveConnect, rejectConnect) => {
    const initTimer = setTimeout(() => {
      dispose();
      rejectConnect(new ModuleBridgeError({ code: "timeout", message: "the Orkestr host did not answer (is this page opened inside Orkestr?)" }));
    }, opts.initTimeoutMs ?? DEFAULT_INIT_TIMEOUT_MS);

    const onMessage = (e: MessageEvent) => {
      // Only the host frame may talk to us.
      if (e.source !== (env.host as unknown)) return;
      const msg = parseHostMessage(e.data);
      if (!msg) return;
      switch (msg.type) {
        case "init": {
          state = { theme: msg.theme, colorScheme: msg.colorScheme === "light" ? "light" : "dark", locale: msg.locale };
          if (apply) {
            applyTheme(env.root, state.theme, state.colorScheme);
            if (env.root) env.root.lang = state.locale;
          }
          if (!init) {
            init = msg;
            clearTimeout(initTimer);
            resolveConnect(handle);
          }
          break;
        }
        case "result": {
          const p = pending.get(msg.id);
          if (!p) return;
          pending.delete(msg.id);
          clearTimeout(p.timer);
          if (msg.ok) p.resolve(msg.result);
          else p.reject(new ModuleBridgeError(msg.error));
          break;
        }
        case "event":
          subscriptions.get(msg.subscription)?.(msg.kind, msg.payload);
          break;
        case "theme":
          state = { ...state, theme: msg.theme, colorScheme: msg.colorScheme === "light" ? "light" : "dark" };
          if (apply) applyTheme(env.root, state.theme, state.colorScheme);
          for (const cb of themeListeners) cb(state.theme, state.colorScheme);
          break;
        case "locale":
          state = { ...state, locale: msg.locale };
          if (apply && env.root) env.root.lang = msg.locale;
          for (const cb of localeListeners) cb(msg.locale);
          break;
      }
    };

    function dispose() {
      if (disposed) return;
      disposed = true;
      env.self.removeEventListener("message", onMessage as EventListener);
      for (const [, p] of pending) {
        clearTimeout(p.timer);
        p.reject(new ModuleBridgeError({ code: "disposed", message: "module bridge disposed" }));
      }
      pending.clear();
      subscriptions.clear();
    }

    const handle: ModuleUiHandle = {
      get moduleId() {
        return init?.moduleId ?? "";
      },
      get view() {
        return init?.view ?? { kind: "panel", id: "" };
      },
      get locale() {
        return state.locale;
      },
      get theme() {
        return state.theme;
      },
      get colorScheme() {
        return state.colorScheme;
      },
      call<M extends MethodName>(method: M, params: ParamsOf<M>, o?: CallOptions): Promise<ResultOf<M>> {
        return request<ResultOf<M>>((id) => ({ ork: BRIDGE_CHANNEL, type: "call", id, method, params }), method, o?.timeoutMs);
      },
      invoke<T>(method: string, params: unknown = {}, o?: CallOptions): Promise<T> {
        return request<T>((id) => ({ ork: BRIDGE_CHANNEL, type: "invoke", id, method, params }), `invoke ${method}`, o?.timeoutMs);
      },
      async subscribe(kinds: string[], callback: EventCallback): Promise<() => void> {
        let subId = "";
        await request<unknown>((id) => {
          subId = id;
          subscriptions.set(id, callback);
          return { ork: BRIDGE_CHANNEL, type: "subscribe", id, kinds: [...new Set(kinds)] };
        }, "subscribe").catch((e: unknown) => {
          subscriptions.delete(subId);
          throw e;
        });
        let active = true;
        return () => {
          if (!active) return;
          active = false;
          subscriptions.delete(subId);
          post({ ork: BRIDGE_CHANNEL, type: "unsubscribe", id: subId });
        };
      },
      async notify(title: string, body?: string): Promise<void> {
        await request<unknown>(
          (id) => (body === undefined ? { ork: BRIDGE_CHANNEL, type: "notify", id, title } : { ork: BRIDGE_CHANNEL, type: "notify", id, title, body }),
          "notify",
        );
      },
      onThemeChange(cb) {
        themeListeners.add(cb);
        return () => themeListeners.delete(cb);
      },
      onLocaleChange(cb) {
        localeListeners.add(cb);
        return () => localeListeners.delete(cb);
      },
      dispose,
    };

    env.self.addEventListener("message", onMessage as EventListener);
    post({ ork: BRIDGE_CHANNEL, type: "ready" });
  });
}
