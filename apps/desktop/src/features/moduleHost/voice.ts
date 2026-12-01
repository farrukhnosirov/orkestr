/**
 * Voice commands of running external modules (`contributes.voiceCommands`).
 * The voice pipeline asks here before its own intent routing: an utterance
 * that is exactly one of a module's phrases (after the wake phrase,
 * ignoring case and punctuation) runs that module command — it opens the
 * module's panel or calls its backend (`modules.invoke`, `command:<id>`).
 */
import { normalize, stripWakePhrase } from "@orkestr/client";

import type { ModuleVoiceCommandDef } from "./contributions";
import { externalVoiceCommands, runExternalCommand } from "./registry";

/** The module voice command an utterance names, or null. */
export function matchModuleVoiceCommand(
  text: string,
  defs: readonly ModuleVoiceCommandDef[] = externalVoiceCommands(),
  wakePhrases: readonly string[] = [],
): ModuleVoiceCommandDef | null {
  if (defs.length === 0) return null;
  const said = stripWakePhrase(text, wakePhrases);
  if (!said) return null;
  for (const def of defs) {
    if (def.phrases.some((p) => normalize(p) === said)) return def;
  }
  return null;
}

export type ModuleVoiceOutcome = { matched: false } | { matched: true; def: ModuleVoiceCommandDef; ok: boolean; error?: unknown };

/** Runs the module voice command an utterance names (if any). */
export async function runModuleVoiceCommand(text: string, wakePhrases: readonly string[] = []): Promise<ModuleVoiceOutcome> {
  const def = matchModuleVoiceCommand(text, externalVoiceCommands(), wakePhrases);
  if (!def) return { matched: false };
  try {
    const ran = await runExternalCommand(def.command);
    return { matched: true, def, ok: ran };
  } catch (error) {
    return { matched: true, def, ok: false, error };
  }
}
