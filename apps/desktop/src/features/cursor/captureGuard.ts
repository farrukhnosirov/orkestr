/**
 * Keeps Orkestr's own windows out of the screenshots of cursor mode
 * (ADR-0050). With an embedded core the cursor service hides them itself;
 * with an external `orkestrd` it cannot (a window's display affinity can be
 * set only by the process that owns it), so the main window asks the shell
 * (`window_exclude_from_capture`) while a session runs and releases the
 * windows after it. Re-sent on every session update, so windows opened during
 * the session are covered too.
 */
import { invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";

import { isMainWindow } from "../../lib/tauri";
import { refreshCursor, useCursorStore, watchCursor } from "./store";

function exclude(on: boolean): void {
  invoke("window_exclude_from_capture", { exclude: on }).catch((e: unknown) => {
    console.warn("window_exclude_from_capture failed", e);
  });
}

/** Starts the guard once the core is connected (main window only). */
export function useCursorCaptureGuard(ready: boolean): void {
  useEffect(() => {
    if (!ready || !isMainWindow()) return;
    // a session can be started outside this window (voice, another client)
    watchCursor();
    void refreshCursor();
    let excluded = false;
    const apply = (active: boolean, changed: boolean) => {
      if (active && changed) exclude(true);
      else if (!active && excluded) exclude(false);
      excluded = active;
    };
    apply(useCursorStore.getState().active, true);
    const off = useCursorStore.subscribe((s, prev) => {
      apply(s.active, s.active !== prev.active || s.status !== prev.status);
    });
    return () => {
      off();
      if (excluded) exclude(false);
    };
  }, [ready]);
}
