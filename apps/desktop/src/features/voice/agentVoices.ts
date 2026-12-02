/**
 * Voice per agent (§30, §33): an agent speaks with its template's
 * `VoiceProfile` (engine, voice, language, rate, pitch, style). Templates
 * and agent → template links are cached from `templates.list` /
 * `agents.get`; `TemplateUpdated`-style changes refresh via `invalidate`.
 * Public API for robots/notifications: `speakAsAgent`.
 */
import type { AgentTemplate, VoiceProfile } from "@orkestr/protocol";

import { maybeClient } from "../../core/client";
import { currentLanguage } from "../../i18n";
import { loadVoiceRuntime } from "./runtime";
import { useVoiceStore } from "./store";
import { optionsForProfile, optionsFromConfig, type SpeakOptions } from "./tts/speaker";

let templates: Map<string, AgentTemplate> | null = null;
let loading: Promise<Map<string, AgentTemplate>> | null = null;
const agentTemplate = new Map<string, string | null>();

export async function loadTemplates(force = false): Promise<Map<string, AgentTemplate>> {
  if (templates && !force) return templates;
  if (loading && !force) return loading;
  const client = maybeClient();
  if (!client) return new Map();
  loading = client.call("templates.list", {}).then(
    (r) => {
      templates = new Map(r.templates.map((tpl) => [tpl.id, tpl]));
      loading = null;
      return templates;
    },
    (e: unknown) => {
      loading = null;
      console.warn("templates.list failed", e);
      return templates ?? new Map<string, AgentTemplate>();
    },
  );
  return loading;
}

export function invalidateAgentVoices(): void {
  templates = null;
  agentTemplate.clear();
}

/** The voice profile of an agent instance (via its template), if any. */
export async function voiceProfileForAgent(agentId: string): Promise<VoiceProfile | null> {
  const client = maybeClient();
  if (!client) return null;
  let tplId = agentTemplate.get(agentId);
  if (tplId === undefined) {
    try {
      const r = await client.call("agents.get", { agentId });
      tplId = r.agent.templateId;
    } catch {
      tplId = null;
    }
    agentTemplate.set(agentId, tplId);
  }
  if (!tplId) return null;
  return voiceProfileForTemplate(tplId);
}

/** A template's effective voice: the user's override (voice config) or the template's own. */
export async function voiceProfileForTemplate(templateId: string): Promise<VoiceProfile | null> {
  const override = useVoiceStore.getState().config?.agentVoices[templateId];
  if (override) return override;
  return (await loadTemplates()).get(templateId)?.voice ?? null;
}

/** Assistant speak options from the current config (null when voice is off). */
export function assistantOptions(): SpeakOptions | null {
  const c = useVoiceStore.getState().config;
  if (!c || !c.enabled) return null;
  return optionsFromConfig(c, currentLanguage());
}

/** A floating robot's voice settings (robot design `voice`), when the agent has a robot. */
export interface RobotVoice {
  enabled: boolean;
  voiceId: string | null;
}

let robotVoiceOf: ((agentId: string) => RobotVoice | null) | null = null;

/** The robots area registers how to look up an agent's robot voice (main window). */
export function registerRobotVoices(resolver: ((agentId: string) => RobotVoice | null) | null): void {
  robotVoiceOf = resolver;
}

/** The robot voice of an agent (null = no robot on screen / no override). */
export function robotVoiceFor(agentId: string | null): RobotVoice | null {
  return agentId && robotVoiceOf ? robotVoiceOf(agentId) : null;
}

/**
 * Speak options of an agent: its template's voice profile (or the user's
 * override), then the robot design's voice id on top (system or cloud voice
 * name, depending on the engine).
 */
export function agentSpeakOptions(profile: VoiceProfile | null, base: SpeakOptions, robot: RobotVoice | null): SpeakOptions {
  const opts = optionsForProfile(profile, base);
  if (!robot?.voiceId) return opts;
  return opts.engine === "OpenAi" ? { ...opts, cloudVoice: robot.voiceId } : { ...opts, systemVoice: robot.voiceId };
}

/** Speak options of an agent's voice (the assistant voice when it has none); `null` when voice is off. */
export async function speakOptionsForAgent(agentId: string | null): Promise<SpeakOptions | null> {
  const base = assistantOptions();
  if (!base) return null;
  const profile = agentId ? await voiceProfileForAgent(agentId) : null;
  return agentSpeakOptions(profile, base, robotVoiceFor(agentId));
}

/**
 * Speaks `text` with an agent's voice (falls back to the assistant voice),
 * through the assistant's speech queue: it never cuts a reply, and Esc /
 * stop phrases silence it like any other speech.
 */
export async function speakAsAgent(agentId: string | null, text: string): Promise<void> {
  const opts = await speakOptionsForAgent(agentId);
  if (!opts) return;
  // Loaded lazily: the controller itself depends on this module (and the
  // runtime stays out of the startup bundle until something speaks).
  const { sayWith } = await loadVoiceRuntime();
  await sayWith(text, opts);
}
