/**
 * Overlays and dialogs that are closed at startup (onboarding, theme editor,
 * layout editor, Mission Control full screen, Window Library…) load on first
 * open, each in its own chunk, so their code is not parsed for the first frame.
 *
 * The wrapper subscribes only to the overlay's `open` flag. Once opened, the
 * real component stays mounted (it renders nothing while closed, as before),
 * so local state, focus restore and exit animations behave exactly as when it
 * was imported statically.
 */
import { type ComponentType, lazy, Suspense, useState } from "react";

export function lazyOverlay(load: () => Promise<ComponentType>, useOpen: () => boolean): ComponentType {
  const Lazy = lazy(() => load().then((component) => ({ default: component })));
  function LazyOverlay() {
    const open = useOpen();
    const [armed, setArmed] = useState(open);
    // Derived state: arm on the first render that sees the overlay open.
    if (open && !armed) setArmed(true);
    if (!armed && !open) return null;
    return (
      // Opens as soon as its chunk arrives (local file, a few ms); no placeholder flash.
      <Suspense fallback={null}>
        <Lazy />
      </Suspense>
    );
  }
  return LazyOverlay;
}
