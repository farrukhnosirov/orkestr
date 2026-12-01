/**
 * Main-window geometry per UI mode (ADR-0035): Assistant mode turns the main
 * window into a compact, centred, always-on-top panel; Orchestra mode
 * restores the previous size / position / maximized state. Browsers and
 * tests: no-op (the layout still switches).
 */
import { availableMonitors, getCurrentWindow, LogicalSize, PhysicalPosition, PhysicalSize } from "@tauri-apps/api/window";

import { isMainWindow } from "../../lib/tauri";
import type { AssistantUiMode } from "./store";

const GEOMETRY_KEY = "orkestr.assistant.orchestraGeometry";
/** Assistant-mode size / position (remembered separately from Orchestra mode). */
const ASSISTANT_GEOMETRY_KEY = "orkestr.assistant.assistantGeometry";
/** Assistant panel default size (logical px). */
export const ASSISTANT_SIZE = { width: 460, height: 680 } as const;
/** Smallest Assistant window the user can resize to (logical px). */
export const ASSISTANT_MIN_SIZE = { width: 400, height: 520 } as const;
/** Orchestra-mode minimum (tauri.conf.json `minWidth` / `minHeight`). */
const ORCHESTRA_MIN_SIZE = { width: 960, height: 600 } as const;

interface Geometry {
  width: number;
  height: number;
  x: number;
  y: number;
  maximized: boolean;
}

function saveGeometry(g: Geometry, key = GEOMETRY_KEY): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(g));
  } catch {
    /* not remembered */
  }
}

function loadGeometry(key = GEOMETRY_KEY): Geometry | null {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as Geometry) : null;
  } catch {
    return null;
  }
}

let applied: AssistantUiMode | null = null;
let stopTracking: (() => void) | null = null;
/** Switches run one after another (a quick double Ctrl+Alt+A must not interleave their awaits). */
let queue: Promise<void> = Promise.resolve();
/** The mode asked for last: a queued switch that is no longer wanted is skipped. */
let wanted: AssistantUiMode | null = null;

/** A rectangle with plain numbers (physical px). */
interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Whether a remembered window would be reachable: its title bar strip
 * overlaps a monitor's work area (a monitor that was unplugged since, or a
 * changed arrangement, would put it off-screen). Unknown monitors: assume yes.
 */
export function onSomeMonitor(g: Rect, monitors: readonly Rect[]): boolean {
  if (monitors.length === 0) return true;
  const bar = { x: g.x, y: g.y, width: g.width, height: Math.min(40, g.height) };
  return monitors.some((m) => {
    const w = Math.min(bar.x + bar.width, m.x + m.width) - Math.max(bar.x, m.x);
    const h = Math.min(bar.y + bar.height, m.y + m.height) - Math.max(bar.y, m.y);
    return w >= Math.min(100, bar.width) && h > 0;
  });
}

async function monitorRects(): Promise<Rect[]> {
  try {
    return (await availableMonitors()).map((m) => ({ x: m.workArea.position.x, y: m.workArea.position.y, width: m.workArea.size.width, height: m.workArea.size.height }));
  } catch {
    return [];
  }
}

/** Remembers the Assistant window's size / position (not while minimized). */
async function captureAssistantGeometry(): Promise<void> {
  const w = getCurrentWindow();
  const [size, pos] = await Promise.all([w.outerSize(), w.outerPosition()]);
  if (size.width < 100 || size.height < 100 || pos.x <= -30000 || pos.y <= -30000) return; // minimized
  saveGeometry({ width: size.width, height: size.height, x: pos.x, y: pos.y, maximized: false }, ASSISTANT_GEOMETRY_KEY);
}

/** While in Assistant mode, user resizes / moves are remembered (debounced). */
async function trackAssistantGeometry(): Promise<void> {
  const w = getCurrentWindow();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const schedule = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (applied === "assistant") void captureAssistantGeometry().catch(() => {});
    }, 400);
  };
  const [a, b] = await Promise.all([w.onResized(schedule), w.onMoved(schedule)]);
  stopTracking = () => {
    clearTimeout(timer);
    a();
    b();
  };
}

/** Applies the window geometry of `mode` (idempotent; switches are serialized). */
export function applyWindowMode(mode: AssistantUiMode): Promise<void> {
  if (!isMainWindow() || wanted === mode) return queue;
  wanted = mode;
  queue = queue.then(() => switchTo(mode)).catch(() => undefined);
  return queue;
}

async function switchTo(mode: AssistantUiMode): Promise<void> {
  // Superseded while it waited (switched back), or already there.
  if (wanted !== mode || applied === mode) return;
  const first = applied === null;
  applied = mode;
  const w = getCurrentWindow();
  try {
    if (mode === "assistant") {
      // On start-up in Assistant mode the stored Orchestra geometry is kept.
      if (!first || !loadGeometry()) {
        const [size, pos, maximized] = await Promise.all([w.outerSize(), w.outerPosition(), w.isMaximized()]);
        saveGeometry({ width: size.width, height: size.height, x: pos.x, y: pos.y, maximized });
      }
      if (await w.isMaximized()) await w.unmaximize();
      await w.setMinSize(new LogicalSize(ASSISTANT_MIN_SIZE.width, ASSISTANT_MIN_SIZE.height));
      const own = loadGeometry(ASSISTANT_GEOMETRY_KEY);
      if (own && onSomeMonitor(own, await monitorRects())) {
        await w.setSize(new PhysicalSize(own.width, own.height));
        await w.setPosition(new PhysicalPosition(own.x, own.y));
      } else {
        await w.setSize(new LogicalSize(ASSISTANT_SIZE.width, ASSISTANT_SIZE.height));
        await w.center();
      }
      await w.setAlwaysOnTop(true);
      stopTracking?.();
      await trackAssistantGeometry();
    } else {
      stopTracking?.();
      stopTracking = null;
      if (!first) await captureAssistantGeometry().catch(() => {});
      await w.setAlwaysOnTop(false);
      await w.setMinSize(new LogicalSize(ORCHESTRA_MIN_SIZE.width, ORCHESTRA_MIN_SIZE.height));
      if (first) return; // started in Orchestra mode: nothing to restore
      const g = loadGeometry();
      if (g && onSomeMonitor(g, await monitorRects())) {
        await w.setSize(new PhysicalSize(g.width, g.height));
        await w.setPosition(new PhysicalPosition(g.x, g.y));
        if (g.maximized) await w.maximize();
      } else {
        await w.maximize();
      }
    }
  } catch (e) {
    console.warn("assistant window mode", e);
  }
}
