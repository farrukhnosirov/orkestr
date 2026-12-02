/**
 * Wires voice + sound once the core connection is ready: loads the voice
 * config, registers the sound environment, the push-to-talk hold hotkey,
 * voice notifications / sound cues for core events, and keeps the local
 * wake-word listener in sync with config, performance mode and focus.
 *
 * The voice runtime (`controller.ts`, via `runtime.ts`) is loaded only while
 * voice is enabled in its settings (wake word, barge-in, watchdog) or when it
 * is used (push-to-talk, a spoken notification): with voice off, the startup
 * bundle and the running app carry none of it.
 */
import type { Event } from "@orkestr/protocol";
import { useEffect } from "react";

import { getClient } from "../../core/client";
import { t } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useSettingsStore } from "../settings/settingsStore";
import { notificationTopics } from "../settings/useShellBootstrap";
import { usePerfStore } from "../performance/perfStore";
import { configureSound, playSound } from "../sound/engine";
import { activeTheme, useThemeStore } from "../theme/themeStore";
import { assistantOptions, robotVoiceFor, speakAsAgent } from "./agentVoices";
import { isHoldEnd, isHoldStart, parseHotkey, yieldsToEditor } from "./hotkey";
import { noticeFromEvent, phraseId, PhraseLimiter, speakDecision } from "./notify/policy";
import { humanProjectName, lowerFirst } from "./pipeline/natural";
import { hushSpeech, loadVoiceRuntime, onVoiceRuntimeLoaded, startListening, stopListening, voiceRuntime } from "./runtime";
import { useVoiceStore } from "./store";
import { startVoiceBroadcast } from "./ui/voiceBridge";

/** Events older than this (replays after reconnect) are never announced. */
const MAX_EVENT_AGE_MS = 60_000;

const limiter = new PhraseLimiter();

function announce(ev: Event): void {
  const n = noticeFromEvent(ev);
  if (!n) return;
  if (Date.now() - Date.parse(ev.ts) > MAX_EVENT_AGE_MS) return;
  playSound(n.cue);
  const v = useVoiceStore.getState();
  const c = v.config;
  if (!c) return;
  const decision = speakDecision(n, {
    config: c.notifications,
    voiceEnabled: c.enabled && assistantOptions() !== null,
    doNotDisturb: useSettingsStore.getState().settings?.doNotDisturb ?? false,
    now: new Date(),
  });
  if (decision !== "speak") return;
  // A robot with its voice on speaks for its agent (RobotHost).
  if (robotVoiceFor(n.agentId ?? null)?.enabled) return;
  // Never talk over the user or a reply in progress.
  if (v.phase !== "idle" || v.speaking) return;
  if (!limiter.admit(n.id, Date.now())) return;
  const phrase = t(`voice:notify.phrases.${phraseId(n)}`, { percent: n.vars.percent ?? 0 });
  // Name the project only when there are several (otherwise it is implied),
  // as a natural sentence rather than a "slug: phrase" prefix.
  const projects = useAppStore.getState().projects;
  const project = n.projectId && projects.length > 1 ? projects.find((p) => p.id === n.projectId)?.name : undefined;
  const text = project ? t("voice:notify.withProject", { project: humanProjectName(project), phrase: lowerFirst(phrase) }) : phrase;
  void speakAsAgent(n.agentId, text);
}

/** Whether the always-on parts of the runtime should run (voice enabled in its settings). */
function voiceWanted(): boolean {
  return useVoiceStore.getState().config?.enabled ?? false;
}

/**
 * Installs the runtime's background parts (wake-word sync, watchdog, barge-in
 * watcher, debug hook) once it is loaded; returns their cleanup.
 */
function installRuntime(m: NonNullable<ReturnType<typeof voiceRuntime>>): () => void {
  void m.syncWakeListener();
  const offVoice = useVoiceStore.subscribe((s, prev) => {
    if (s.config !== prev.config) void m.syncWakeListener();
  });
  const offDebug = m.installVoiceDebugHook();
  // ADR-0056: restarts a stalled / failed wake listener and resets a stuck pipeline phase.
  const offWatchdog = m.installVoiceWatchdog();
  // Barge-in (ADR-0054): the stop-phrase spotter follows speaking / thinking / cursor control.
  const offBarge = m.installBargeWatcher();
  const offSettings = useSettingsStore.subscribe((s, prev) => {
    if (s.settings?.performanceMode !== prev.settings?.performanceMode) void m.syncWakeListener();
  });
  // Effective mode (auto Battery Saver on battery) pauses / resumes the wake listener.
  const offPerf = usePerfStore.subscribe((s, prev) => {
    if (s.mode !== prev.mode) void m.syncWakeListener();
  });
  return () => {
    offVoice();
    offDebug();
    offWatchdog();
    offBarge();
    offSettings();
    offPerf();
    m.shutdownVoice();
  };
}

export function useVoiceBootstrap(ready: boolean): void {
  // Config + sound environment; the runtime follows `config.enabled` (or first use).
  useEffect(() => {
    if (!ready) return;
    configureSound(() => {
      const c = useVoiceStore.getState().config;
      const s = useSettingsStore.getState().settings;
      if (!c) return null;
      return {
        config: c.sound,
        doNotDisturb: s?.doNotDisturb ?? false,
        performanceMode: usePerfStore.getState().mode,
        themeId: useAppStore.getState().themeId,
        themeSounds: activeTheme(useThemeStore.getState()).sounds,
      };
    });
    let disposed = false;
    let uninstall: (() => void) | null = null;
    const attach = () => {
      if (disposed || uninstall) return;
      const m = voiceRuntime();
      if (m) uninstall = installRuntime(m);
    };
    const follow = () => {
      if (voiceWanted()) {
        if (voiceRuntime()) attach();
        else
          void loadVoiceRuntime()
            .then(attach)
            .catch((e: unknown) => console.warn("voice runtime failed to load", e));
      } else if (voiceRuntime()) {
        // Used without being enabled (a spoken notification): keep the listener in sync.
        attach();
      }
    };
    void useVoiceStore.getState().load().then(follow);
    const offVoice = useVoiceStore.subscribe((s, prev) => {
      if (s.config !== prev.config) follow();
    });
    // The runtime loaded by first use (push-to-talk, the HUD, a notification) wires itself in too.
    const offLoaded = onVoiceRuntimeLoaded(attach);
    const offBridge = startVoiceBroadcast();
    return () => {
      disposed = true;
      offVoice();
      offLoaded();
      offBridge();
      uninstall?.();
      uninstall = null;
      configureSound(() => null);
    };
  }, [ready]);

  // Voice notifications + sound cues for core events.
  useEffect(() => {
    if (!ready) return;
    let key = "";
    let unsubscribe: (() => void) | null = null;
    const resubscribe = () => {
      const ids = useAppStore.getState().projects.map((p) => p.id);
      const next = ids.join(",");
      if (unsubscribe && next === key) return;
      key = next;
      unsubscribe?.();
      unsubscribe = getClient().subscribe(notificationTopics(ids), announce);
    };
    resubscribe();
    const off = useAppStore.subscribe((s, prev) => {
      if (s.projects !== prev.projects) resubscribe();
    });
    return () => {
      off();
      unsubscribe?.();
    };
  }, [ready]);

  // Esc while the assistant speaks silences it (barge-in itself runs with the runtime).
  useEffect(() => {
    if (!ready) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || !useVoiceStore.getState().speaking) return;
      hushSpeech();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [ready]);

  // Push-to-talk: hold the hotkey (default Ctrl+Space) while speaking.
  useEffect(() => {
    if (!ready) return;
    let holding = false;
    const hotkey = () => parseHotkey(useVoiceStore.getState().config?.pushToTalkHotkey ?? "Ctrl+Space");
    const onDown = (e: KeyboardEvent) => {
      const h = hotkey();
      const c = useVoiceStore.getState().config;
      if (!h || !c?.enabled || !isHoldStart(e, h)) return;
      // Ctrl+Space & co. belong to the code editor / terminal while they have focus.
      if (yieldsToEditor(e.target, h)) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat || holding) return;
      holding = true;
      void startListening("PushToTalk");
    };
    const onUp = (e: KeyboardEvent) => {
      const h = hotkey();
      if (!holding || !h || !isHoldEnd(e, h)) return;
      holding = false;
      void stopListening();
    };
    const onBlur = () => {
      if (!holding) return;
      holding = false;
      void stopListening();
    };
    window.addEventListener("keydown", onDown, { capture: true });
    window.addEventListener("keyup", onUp, { capture: true });
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onDown, { capture: true });
      window.removeEventListener("keyup", onUp, { capture: true });
      window.removeEventListener("blur", onBlur);
    };
  }, [ready]);
}
