import { clsx } from "clsx";
import { lazy, Suspense, useCallback, useEffect, useState } from "react";

import { CommandPalette } from "./components/CommandPalette";
import { LauncherConfirmDialog, LauncherToast } from "./features/vscode/ExtensionLauncher";
import { ConnectionScreen } from "./components/ConnectionScreen";
import { CreateProjectDialog } from "./components/CreateProjectDialog";
import { CornerStack } from "./components/CornerStack";
import { ProjectRail } from "./components/ProjectRail";
import { StatusBar } from "./components/StatusBar";
import { TitleBar } from "./components/TitleBar";
import { Workspace } from "./components/Workspace";
import { bootstrapCore } from "./core/client";
import { registerLayoutFeature } from "./features/layout/register";
import { AiUiLayer } from "./features/aiui/AiUiLayer";
import { AssistantTitleBar } from "./features/assistant/AssistantTitleBar";
import { registerAssistantFeature, useAssistantMode } from "./features/assistant/register";
import { registerJarvisFeature, useJarvisBootstrap } from "./features/jarvis/register";
import { registerCursorFeature } from "./features/cursor/register";
import { useCursorCaptureGuard } from "./features/cursor/captureGuard";
import { useAssistantStore } from "./features/assistant/store";
import { BootHost, useBootMirror } from "./features/boot";
import { VisualLayer } from "./features/performance/VisualLayer";
import { registerRemoteSyncFeature } from "./features/remoteSync/register";
import { registerSecurityFeature } from "./features/security/register";
import { SecurityLayer } from "./features/security/SecurityLayer";
import { CHORD_TIMEOUT_MS, chordCommand, isModifierKey, isReservedShortcut, shortcutCommand } from "./features/commands/dispatch";
import { availableCommands, matchesShortcut } from "./features/commands/registry";
import { Toasts } from "./features/notifications/NotificationCenter";
import { ResumeCard } from "./features/resume/ResumeCard";
import { OrbHost, registerOrbFeature } from "./features/orb/register";
import { SettingsView } from "./features/settings/SettingsView";
import { useShellBootstrap } from "./features/settings/useShellBootstrap";
import { registerThemeFeature } from "./features/theme/register";
import { ThemeBackdrop, useThemeEngine } from "./features/theme/ThemeRuntime";
import { useVoiceBootstrap, VoiceHud } from "./features/voice";
import { WelcomePage } from "./features/workbench/WelcomePage";
import { moduleOfFeature } from "./modules/catalog";
import { useModuleTransitions } from "./modules/runtime";
import { useModuleActive } from "./modules/store";
import { useAppStore } from "./store/app";
import { lazyOverlay } from "./components/lazyOverlay";
import { useLayoutStore } from "./features/layout/store";
import { useOnboardingStore } from "./features/onboarding/onboardingStore";
import { useThemeStore } from "./features/theme/themeStore";
import { useWindowLibraryStore } from "./features/windowLibrary/store";
import { useWorkbenchStore } from "./features/workbench/store";
import { useMissionControlStore } from "./panels/MissionControl/store";

// Assistant mode only (ADR-0035): its surface loads when the mode is first entered.
const AssistantSurface = lazy(() => import("./features/assistant/AssistantSurface").then((m) => ({ default: m.AssistantSurface })));

// Overlays closed at startup load on first open (own chunks) and then stay mounted.
const OnboardingWizard = lazyOverlay(
  () => import("./features/onboarding/OnboardingWizard").then((m) => m.OnboardingWizard),
  () => useOnboardingStore((s) => s.open),
);
const ThemeEditor = lazyOverlay(
  () => import("./features/theme/ThemeEditor").then((m) => m.ThemeEditor),
  () => useThemeStore((s) => s.editorOpen),
);
const LayoutEditorPanel = lazyOverlay(
  () => import("./features/layout/LayoutEditor").then((m) => m.LayoutEditorPanel),
  () => useLayoutStore((s) => s.editorOpen),
);
const LayoutDialogs = lazyOverlay(
  () => import("./features/layout/LayoutDialogs").then((m) => m.LayoutDialogs),
  () => useLayoutStore((s) => Boolean(s.dialog)),
);
const WorkbenchDialogs = lazyOverlay(
  () => import("./features/workbench/WorkbenchDialogs").then((m) => m.WorkbenchDialogs),
  () => useWorkbenchStore((s) => Boolean(s.cloneOpen || s.entryPrompt || s.pathPrompt || s.outsideFile)),
);
const MissionControlOverlay = lazyOverlay(
  () => import("./panels/MissionControl").then((m) => m.MissionControlOverlay),
  () => useMissionControlStore((s) => s.fullscreen),
);
const WindowLibrary = lazyOverlay(
  () => import("./features/windowLibrary/WindowLibrary").then((m) => m.WindowLibrary),
  () => useWindowLibraryStore((s) => s.open),
);

registerSecurityFeature();
registerRemoteSyncFeature();
registerThemeFeature();
registerLayoutFeature();
registerAssistantFeature();
registerJarvisFeature();
registerCursorFeature();
registerOrbFeature();


function useGlobalShortcuts() {
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  useEffect(() => {
    // Ctrl+K opens the palette and also arms VS Code-style chords
    // (`Ctrl+K Ctrl+O`): a matching second key within CHORD_TIMEOUT_MS runs
    // the chord command instead (and closes the palette again).
    let chordAt = 0;
    const onKey = (e: KeyboardEvent) => {
      if (isModifierKey(e.key)) return;
      const ctx = { projectId: useAppStore.getState().activeProjectId };
      // Commands of disabled modules neither run nor reserve their keys.
      const commands = availableCommands();
      if (chordAt !== 0) {
        const armed = Date.now() - chordAt <= CHORD_TIMEOUT_MS;
        chordAt = 0;
        const chord = armed ? chordCommand("Ctrl+K", e, commands, ctx) : null;
        if (chord) {
          e.preventDefault();
          e.stopPropagation();
          setPaletteOpen(false);
          void chord.run(ctx);
          return;
        }
      }
      if (matchesShortcut(e, "Ctrl+K")) {
        e.preventDefault();
        // Keep Ctrl+K away from Monaco: there it starts a chord (Ctrl+K Ctrl+C …)
        // and the editor would swallow the next key — the palette's Enter.
        e.stopPropagation();
        setPaletteOpen(!useAppStore.getState().paletteOpen);
        chordAt = Date.now();
        return;
      }
      // Registry commands with shortcuts (§54).
      // In a terminal only `inTerminal` commands fire; other keys reach the shell.
      const cmd = shortcutCommand(e, commands, ctx);
      if (!cmd) {
        // A known shortcut whose command is off right now: do nothing, but do
        // not let the WebView run its own action (Ctrl+P → print dialog).
        if (isReservedShortcut(e, commands)) e.preventDefault();
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      void cmd.run(ctx);
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () => window.removeEventListener("keydown", onKey, { capture: true });
  }, [setPaletteOpen]);
}

export function App() {
  const [ready, setReady] = useState(false);
  // No project open (closed, or none yet): the Welcome page takes the main area.
  // The workspace stays mounted underneath so the layout is kept.
  const showWelcome = useAppStore((s) => s.projectsLoaded && s.activeProjectId === null);
  // Background features of optional modules start only once the module state is
  // known and the module is enabled (Orkestr 2.0); disabling stops them.
  const voiceActive = useModuleActive(moduleOfFeature("voice"));
  const computerActive = useModuleActive(moduleOfFeature("cursor"));
  useThemeEngine(ready);
  useGlobalShortcuts();
  useShellBootstrap(ready);
  useModuleTransitions();
  useVoiceBootstrap(ready && voiceActive); // voice-sound (Phase 3)
  useAssistantMode(ready); // computer assistant (ADR-0035)
  useJarvisBootstrap(ready && voiceActive); // Jarvis persona & conversation (ADR-0049)
  useBootMirror(ready); // startup animation environment (ADR-0053)
  useCursorCaptureGuard(ready && computerActive); // own windows out of cursor-mode screenshots (ADR-0050)
  const assistantMode = useAssistantStore((s) => s.mode === "assistant");

  const boot = useCallback(() => {
    bootstrapCore().then(
      () => setReady(true),
      (e: unknown) => console.error("core bootstrap failed", e),
    );
  }, []);

  useEffect(() => {
    boot();
  }, [boot]);

  return (
    <div className={clsx("app", assistantMode && "app--assistant")}>
      <ThemeBackdrop />
      <VisualLayer connected={ready} />
      {/* Assistant mode (ADR-0035) is its own compact shell: slim bar + assistant card only. */}
      {assistantMode ? <AssistantTitleBar /> : <TitleBar />}
      {ready && assistantMode && (
        <main className="app__assistant">
          <Suspense fallback={null}>
            <AssistantSurface />
          </Suspense>
        </main>
      )}
      {ready ? (
        // Assistant mode keeps the workspace mounted (layout, editors, terminals) but hidden.
        <div className={clsx("app__body", assistantMode && "app__body--hidden")} aria-hidden={assistantMode || undefined}>
          <ProjectRail />
          <main className="app__main">
            <div className={clsx("app__workspace", showWelcome && "app__workspace--hidden")} aria-hidden={showWelcome || undefined}>
              <Workspace />
            </div>
            {showWelcome && <WelcomePage />}
          </main>
        </div>
      ) : (
        <ConnectionScreen onRetry={boot} />
      )}
      {!assistantMode && <StatusBar />}
      <CommandPalette />
      {ready && <LauncherConfirmDialog />}
      <CreateProjectDialog />
      <SecurityLayer connected={ready} />
      {ready && (
        <>
          <SettingsView />
          <OnboardingWizard />
          <ThemeEditor />
          <LayoutEditorPanel />
          <LayoutDialogs />
          <WorkbenchDialogs />
          <MissionControlOverlay />
          <WindowLibrary />
          <OrbHost />
          {!assistantMode && voiceActive && <VoiceHud />}
        </>
      )}
      <CornerStack>
        {ready && !assistantMode && <ResumeCard />}
        {ready && <LauncherToast />}
        {/* The AI UI proposal card stacks with the toasts instead of under them. */}
        {ready && <AiUiLayer connected={ready} />}
        <Toasts />
      </CornerStack>
      {/* Startup animation (ADR-0053): over the connection screen while the core starts. */}
      <BootHost ready={ready} compact={assistantMode} />
    </div>
  );
}
