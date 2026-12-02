/**
 * The voice HUD, loaded on first use: its code (and the voice runtime it
 * drives, with the Jarvis reactor) is not part of the startup bundle. It
 * mounts once the HUD is opened, a voice command runs or the runtime was
 * loaded for another reason, and then stays mounted.
 */
import { lazy, Suspense, useEffect, useState } from "react";

import { useVoiceRuntimeLoaded } from "../runtime";
import { useVoiceStore } from "../store";

const LazyVoiceHud = lazy(() => import("./VoiceHud").then((m) => ({ default: m.VoiceHud })));

export function VoiceHud() {
  const hudOpen = useVoiceStore((s) => s.hudOpen);
  const busy = useVoiceStore((s) => s.phase !== "idle");
  const runtime = useVoiceRuntimeLoaded();
  const wanted = hudOpen || busy || runtime;
  const [mounted, setMounted] = useState(wanted);
  useEffect(() => {
    if (wanted) setMounted(true);
  }, [wanted]);
  if (!mounted && !wanted) return null;
  return (
    <Suspense fallback={null}>
      <LazyVoiceHud />
    </Suspense>
  );
}
