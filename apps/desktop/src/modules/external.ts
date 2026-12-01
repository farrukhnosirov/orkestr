/**
 * External modules in the module store (Orkestr 2.0, stage 4): `modules.list`
 * says whether one is enabled and running; its install record (manifest,
 * quarantine, signer, backend state) comes from `modules.installed`
 * (`ModulesState.installed`). Contributions (panels, commands, settings,
 * status bar, voice, menus) are offered only while a module is enabled
 * **and** running — see {@link isExternalActive}.
 *
 * Pure apart from reading the module store: safe for registries and tests.
 */
import type { ExternalModuleStatus, ModuleManifest } from "@orkestr/module-sdk";
import type { ModuleInfo } from "@orkestr/protocol";

import { type ModulesState, useModulesStore } from "./store";

/** What the external module queries read. */
export type ExternalSnapshot = Pick<ModulesState, "status" | "modules" | "installed">;
type Installed = Pick<ModulesState, "installed">;

const current = (): ExternalSnapshot => useModulesStore.getState();

/** Host record of an external module (manifest, quarantine, signer, backend state). */
export function externalStatusOf(info: ModuleInfo | undefined, s: Installed = current()): ExternalModuleStatus | null {
  if (!info || info.kind !== "external") return null;
  return s.installed[info.id] ?? null;
}

/** Manifest of an external module, when the core reported it. */
export function manifestOf(info: ModuleInfo | undefined, s: Installed = current()): ModuleManifest | null {
  return externalStatusOf(info, s)?.module.manifest ?? null;
}

/** Quarantine reason (after repeated crashes; "" when none was given), or null. */
export function quarantineReason(info: ModuleInfo | undefined, s: Installed = current()): string | null {
  const ext = externalStatusOf(info, s);
  if (!ext) return null;
  if (ext.module.quarantined !== undefined && ext.module.quarantined !== null) return ext.module.quarantined;
  return ext.state === "quarantined" ? (ext.error ?? info?.error ?? "") : null;
}

/** Whether the emergency stop stopped this enabled module's backend (it waits for the user to start it). */
export function stoppedByEmergency(info: ModuleInfo | undefined, s: Installed = current()): boolean {
  if (!info || info.kind !== "external" || !info.enabled || info.state !== "stopped") return false;
  return externalStatusOf(info, s)?.stopReason === "emergencyStop";
}

/**
 * Built-in modules an enabled external module requires that are disabled:
 * the core does not start it until they are enabled (then it starts by itself).
 */
export function waitingForModules(info: ModuleInfo | undefined, all: readonly ModuleInfo[]): string[] {
  if (!info || info.kind !== "external" || !info.enabled) return [];
  return info.requires.filter((id) => {
    const req = all.find((m) => m.id === id);
    return req !== undefined && req.kind === "builtin" && !req.enabled;
  });
}

/** Whether the module has a backend process (start / stop / log make sense). */
export function hasBackend(info: ModuleInfo | undefined, s: Installed = current()): boolean {
  const ext = externalStatusOf(info, s);
  return ext !== null && ext.state !== "none" && ext.module.manifest.backend !== undefined && ext.module.manifest.backend !== null;
}

/**
 * Whether an external module's contributions are offered: enabled, not
 * quarantined and running (a UI-only module runs while it is enabled).
 */
export function isExternalActive(info: ModuleInfo | undefined, s: Installed = current()): boolean {
  if (!info || info.kind !== "external" || !info.enabled || !manifestOf(info, s)) return false;
  if (quarantineReason(info, s) !== null) return false;
  return info.state === "running";
}

/** External modules the core lists (installed), in list order. */
export function externalModules(s: Pick<ModulesState, "modules"> = current()): ModuleInfo[] {
  return s.modules.filter((m) => m.kind === "external");
}

/** Manifests of the active external modules (sorted by name for stable menus). */
export function activeExternalManifests(s: ExternalSnapshot = current()): ModuleManifest[] {
  if (s.status !== "ready") return [];
  return externalModules(s)
    .filter((m) => isExternalActive(m, s))
    .map((m) => manifestOf(m, s))
    .filter((m): m is ModuleManifest => m !== null)
    .sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
}

/** Manifest of an installed external module by id (active or not). */
export function installedManifest(id: string, s: Installed = current()): ModuleManifest | null {
  return s.installed[id]?.module.manifest ?? null;
}
