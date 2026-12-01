/**
 * Module state of the core (Orkestr 2.0): `modules.list` on every
 * (re)connect, live `ModulesChanged` events, `modules.setEnabled`, and the
 * live status bar texts external module backends set (`ModuleStatusItem`).
 *
 * Until the list is known — and against an older core without the
 * `modules.*` area — every module counts as enabled (the UI behaves as before
 * modules existed). Features that start background work (voice, orb, HUD,
 * cursor) wait for `modulesSettled()` instead, so a disabled module never
 * starts and stops again.
 */
import { OrkestrError, type OrkestrClient } from "@orkestr/client";
import type { ExternalModuleStatus, LocalizedText } from "@orkestr/module-sdk";
import type { ModuleInfo, SetModuleEnabledResult } from "@orkestr/protocol";
import { isEventKind, TOPIC_GLOBAL } from "@orkestr/protocol";
import { useMemo } from "react";
import { create } from "zustand";

import type { ModuleRequirement } from "./catalog";

export type ModulesStatus = "idle" | "loading" | "ready" | "unsupported" | "error";

/** Text / tooltip a module backend set for one of its status bar items (`modules.statusItem`). */
export interface StatusItemOverride {
  text?: LocalizedText;
  /** `""` hides the manifest tooltip. */
  tooltip?: LocalizedText;
}

/** Key of a status bar override: `<moduleId>/<itemId>`. */
export const statusItemKey = (moduleId: string, itemId: string): string => `${moduleId}/${itemId}`;

export interface ModulesState {
  status: ModulesStatus;
  modules: ModuleInfo[];
  /** A change needs an app restart to take effect (last `setEnabled` said so). */
  restartRequired: boolean;
  /** Last load error (status `error`). */
  error: string | null;
  /**
   * Install records of external modules by id (`modules.installed`: manifest,
   * quarantine, signer, backend state) — what their contributions are built from.
   */
  installed: Readonly<Record<string, ExternalModuleStatus>>;
  /**
   * Live status bar texts of running external modules by {@link statusItemKey}
   * (dropped when the module stops running).
   */
  statusItems: Readonly<Record<string, StatusItemOverride>>;
  /** Replaces the list (load / event / setEnabled). */
  apply: (modules: ModuleInfo[], restartRequired?: boolean) => void;
  /** Replaces the external install records. */
  applyInstalled: (list: readonly ExternalModuleStatus[]) => void;
  patch: (p: Partial<Pick<ModulesState, "status" | "error" | "restartRequired">>) => void;
  /** Merges a `ModuleStatusItem` update (ignored unless the module runs). */
  setStatusItem: (moduleId: string, itemId: string, update: StatusItemOverride) => void;
}

/** Overrides of modules that still run (the others fall back to their manifest texts). */
function keepRunningOverrides(
  items: Readonly<Record<string, StatusItemOverride>>,
  modules: readonly ModuleInfo[],
): Readonly<Record<string, StatusItemOverride>> {
  const keys = Object.keys(items);
  if (keys.length === 0) return items;
  const running = new Set(modules.filter((m) => m.kind === "external" && m.state === "running").map((m) => m.id));
  const kept = keys.filter((k) => running.has(k.slice(0, k.indexOf("/"))));
  return kept.length === keys.length ? items : Object.fromEntries(kept.map((k) => [k, items[k]!]));
}

export const useModulesStore = create<ModulesState>()((set) => ({
  status: "idle",
  modules: [],
  restartRequired: false,
  error: null,
  installed: {},
  statusItems: {},
  apply: (modules, restartRequired) =>
    set((s) => ({
      status: "ready",
      modules,
      error: null,
      restartRequired: restartRequired ?? s.restartRequired,
      statusItems: keepRunningOverrides(s.statusItems, modules),
    })),
  applyInstalled: (list) => set({ installed: Object.fromEntries(list.map((m) => [m.module.manifest.id, m])) }),
  patch: (p) => set(p),
  setStatusItem: (moduleId, itemId, update) =>
    set((s) => {
      if (!s.modules.some((m) => m.id === moduleId && m.kind === "external" && m.state === "running")) return s;
      const key = statusItemKey(moduleId, itemId);
      const next: StatusItemOverride = { ...s.statusItems[key] };
      if (update.text !== undefined) next.text = update.text;
      if (update.tooltip !== undefined) next.tooltip = update.tooltip;
      return { statusItems: { ...s.statusItems, [key]: next } };
    }),
}));

// ── RPC ──────────────────────────────────────────────────────────────────────

let client: OrkestrClient | null = null;
let offSync: (() => void) | null = null;

/** Whether the core lacks the `modules.*` area (older core). */
export function isUnknownMethod(e: unknown): boolean {
  if (!(e instanceof OrkestrError)) return false;
  return (e.code === "bad_request" || e.code === "not_found") && /unknown method/i.test(e.message);
}

let installedLoad: Promise<void> | null = null;
let installedAgain = false;

/**
 * Loads the install records of external modules (`modules.installed`) when
 * the list has any (else clears them). Coalesces bursts of `ModulesChanged`.
 */
export async function loadInstalled(c: OrkestrClient | null = client): Promise<void> {
  if (!c) return;
  if (!useModulesStore.getState().modules.some((m) => m.kind === "external")) {
    if (Object.keys(useModulesStore.getState().installed).length > 0) useModulesStore.getState().applyInstalled([]);
    return;
  }
  if (installedLoad) {
    installedAgain = true;
    return installedLoad;
  }
  installedLoad = (async () => {
    do {
      installedAgain = false;
      try {
        // Install records travel as JSON (`ExternalModuleStatus` of `@orkestr/module-sdk`).
        const r = await c.call("modules.installed", {});
        const list = Array.isArray(r?.modules) ? (r.modules as unknown as ExternalModuleStatus[]) : [];
        useModulesStore.getState().applyInstalled(list.filter((m) => typeof m?.module?.manifest?.id === "string"));
      } catch (e) {
        // An older core without `modules.installed`: external modules stay without contributions.
        if (!isUnknownMethod(e)) console.warn("modules.installed failed", e);
      }
    } while (installedAgain);
  })().finally(() => {
    installedLoad = null;
  });
  return installedLoad;
}

/** Loads `modules.list`. An older core without the method → `unsupported` (all enabled). */
export async function loadModules(c: OrkestrClient | null = client): Promise<void> {
  if (!c) return;
  const store = useModulesStore.getState();
  if (store.status !== "ready") store.patch({ status: "loading" });
  try {
    const { modules } = await c.call("modules.list", {});
    useModulesStore.getState().apply(modules);
    await loadInstalled(c);
  } catch (e) {
    if (isUnknownMethod(e)) useModulesStore.getState().patch({ status: "unsupported", error: null });
    else useModulesStore.getState().patch({ status: "error", error: e instanceof Error ? e.message : String(e) });
  }
}

/**
 * Wires a client: reload on every (re)connect, follow `ModulesChanged`.
 * Called once per window from `bootstrapCore`; idempotent per client.
 */
export function startModulesSync(c: OrkestrClient): () => void {
  if (client === c && offSync) return offSync;
  offSync?.();
  client = c;
  const offState = c.onStateChange((state) => {
    if (state === "open") void loadModules(c);
  });
  const offEvents = c.subscribe([TOPIC_GLOBAL], (ev) => {
    if (isEventKind(ev, "ModulesChanged")) {
      useModulesStore.getState().apply(ev.payload.modules);
      void loadInstalled(c);
    } else if (isEventKind(ev, "ModuleStatusItem")) {
      const p = ev.payload;
      useModulesStore.getState().setStatusItem(p.moduleId, p.id, {
        ...(p.text !== undefined ? { text: p.text as LocalizedText } : {}),
        ...(p.tooltip !== undefined ? { tooltip: p.tooltip as LocalizedText } : {}),
      });
    }
  });
  offSync = () => {
    offState();
    offEvents();
    offSync = null;
    if (client === c) client = null;
  };
  return offSync;
}

/**
 * Enables / disables a module (`modules.setEnabled`). `cascade` also disables
 * the enabled modules that require it (without it the core answers
 * `conflict`). Enabling pulls the module's requirements in automatically.
 */
export async function setModuleEnabled(id: string, enabled: boolean, cascade = false): Promise<SetModuleEnabledResult> {
  const c = client;
  if (!c) throw new OrkestrError("disconnected", "not connected");
  const result = await c.call("modules.setEnabled", { id, enabled, cascade });
  useModulesStore.getState().apply(result.modules, useModulesStore.getState().restartRequired || result.restartRequired);
  // An external module's install record changes with it (backend state, quarantine lifted).
  if (result.modules.some((m) => m.id === id && m.kind === "external")) void loadInstalled(c);
  return result;
}

// ── queries ──────────────────────────────────────────────────────────────────

/** Info of a module, if the core listed it. */
export function moduleInfo(id: string, s: Pick<ModulesState, "modules"> = useModulesStore.getState()): ModuleInfo | undefined {
  return s.modules.find((m) => m.id === id);
}

function enabledIn(id: string, s: Pick<ModulesState, "status" | "modules">): boolean {
  if (s.status !== "ready") return true;
  const info = s.modules.find((m) => m.id === id);
  return info ? info.enabled : true;
}

/**
 * Whether a UI element with this requirement is available. Core (undefined)
 * is always on; a list means "any of them"; unknown state and modules the
 * core does not list count as enabled.
 */
export function isModuleEnabled(req: ModuleRequirement | undefined, s: Pick<ModulesState, "status" | "modules"> = useModulesStore.getState()): boolean {
  if (req === undefined) return true;
  if (typeof req === "string") return enabledIn(req, s);
  return req.length === 0 || req.some((id) => enabledIn(id, s));
}

/** Whether the module state is final (loaded, older core, or failed to load). */
export function modulesSettled(s: Pick<ModulesState, "status"> = useModulesStore.getState()): boolean {
  return s.status === "ready" || s.status === "unsupported" || s.status === "error";
}

/** Whether the core reports module management (the Modules section can toggle). */
export function modulesSupported(s: Pick<ModulesState, "status"> = useModulesStore.getState()): boolean {
  return s.status === "ready";
}

/** React: availability of a requirement (re-renders when modules change). */
export function useModuleEnabled(req: ModuleRequirement | undefined): boolean {
  const status = useModulesStore((s) => s.status);
  const modules = useModulesStore((s) => s.modules);
  return useMemo(() => isModuleEnabled(req, { status, modules }), [req, status, modules]);
}

/**
 * React: whether a background feature of a module may start — the module
 * state is known and the module is enabled.
 */
export function useModuleActive(req: ModuleRequirement | undefined): boolean {
  const status = useModulesStore((s) => s.status);
  const modules = useModulesStore((s) => s.modules);
  return modulesSettled({ status }) && isModuleEnabled(req, { status, modules });
}

/**
 * React: a counter that changes whenever module availability may have
 * changed — a dependency for memoized registry lists.
 */
export function useModulesVersion(): string {
  const status = useModulesStore((s) => s.status);
  const modules = useModulesStore((s) => s.modules);
  const installed = useModulesStore((s) => s.installed);
  // External modules also change with their runtime state, version and
  // install record (their contributions are offered only while they run,
  // see `modules/external.ts`).
  return useMemo(() => {
    const list = modules.map((m) => `${m.id}=${m.enabled ? 1 : 0}${m.kind === "external" ? `/${m.state}/${m.version}` : ""}`).join(",");
    const ext = Object.values(installed)
      .map((x) => `${x.module.manifest.id}@${x.module.manifest.version}/${x.module.sha256}/${x.state}/${x.module.quarantined ?? ""}`)
      .join(",");
    return `${status}:${list}|${ext}`;
  }, [status, modules, installed]);
}

/** The client wired by `startModulesSync` (null before / in plain tests). */
export function modulesClient(): OrkestrClient | null {
  return client;
}

/** Test helper: back to the initial state, no client. */
export function resetModulesForTests(): void {
  offSync?.();
  client = null;
  installedLoad = null;
  installedAgain = false;
  useModulesStore.setState({ status: "idle", modules: [], restartRequired: false, error: null, installed: {}, statusItems: {} });
}

/** Test helper: use this client for `setModuleEnabled` without wiring events. */
export function setModulesClientForTests(c: OrkestrClient | null): void {
  client = c;
}
