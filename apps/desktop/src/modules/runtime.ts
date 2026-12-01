/**
 * Live reactions of the main window to modules being switched off: close the
 * voice HUD of the voice module (the HUD window is core and stays) and leave assistant
 * mode when the computer module goes away. Starting is handled by the
 * bootstrap hooks, which only run while their module is active
 * (`useModuleActive`). External modules stopped by the emergency stop get a
 * notification with "Start" (`emergencyNotices.ts`).
 */
import { useEffect } from "react";

import { useAssistantStore } from "../features/assistant/store";
import { useVoiceStore } from "../features/voice/store";
import { type BuiltinModuleId, moduleOfFeature } from "./catalog";
import { watchEmergencyStoppedModules } from "./emergencyNotices";
import { isModuleEnabled, modulesSettled, useModulesStore, type ModulesState } from "./store";

type Snapshot = Pick<ModulesState, "status" | "modules">;

/** Whether a module is (now) known to be disabled and was not before. */
export function becameDisabled(module: BuiltinModuleId, prev: Snapshot, next: Snapshot): boolean {
  const offNow = modulesSettled(next) && !isModuleEnabled(module, next);
  const offBefore = modulesSettled(prev) && !isModuleEnabled(module, prev);
  return offNow && !offBefore;
}

/** Applies the "module disabled" side effects for a state change. */
export function applyModuleTransitions(prev: Snapshot, next: Snapshot): void {
  if (becameDisabled(moduleOfFeature("voice"), prev, next)) {
    useVoiceStore.getState().setHudOpen(false);
  }
  if (becameDisabled(moduleOfFeature("assistant"), prev, next) && useAssistantStore.getState().mode === "assistant") {
    useAssistantStore.getState().setMode("orchestra");
  }
}

/** Main window: follow module changes (see `applyModuleTransitions`). */
export function useModuleTransitions(): void {
  useEffect(() => {
    const initial = useModulesStore.getState();
    applyModuleTransitions({ status: "idle", modules: [] }, initial);
    const offEmergency = watchEmergencyStoppedModules();
    const offTransitions = useModulesStore.subscribe((s, prev) => {
      if (s.status !== prev.status || s.modules !== prev.modules) applyModuleTransitions(prev, s);
    });
    return () => {
      offTransitions();
      offEmergency();
    };
  }, []);
}
