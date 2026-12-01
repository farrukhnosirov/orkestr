/**
 * Autosave must not lose an arrangement: a save the core rejected is kept
 * pending and retried (regression: it was marked saved before the answer),
 * and a failed startup read of the stored layouts is retried instead of
 * switching autosave off for the whole session.
 */
import type { LayoutsState } from "@orkestr/protocol";
import type { DockviewApi } from "dockview-react";
import { afterEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({
  calls: [] as string[],
  failSaves: 0,
  failLists: 0,
  state: { deviceId: "d1", activeId: "coding", layouts: [] } as unknown,
}));

vi.mock("../../core/client", () => ({
  maybeClient: () => ({
    call: async (method: string) => {
      core.calls.push(method);
      if (method === "ui.layoutsSave" && core.failSaves > 0) {
        core.failSaves -= 1;
        throw new Error("core restarting");
      }
      if (method === "ui.layoutsList" && core.failLists > 0) {
        core.failLists -= 1;
        throw new Error("core starting");
      }
      return core.state as LayoutsState;
    },
  }),
}));

import { attachDock, detachDock } from "./controller";
import { useLayoutStore } from "./store";

/** One-group dockview stand-in whose layout listener the test can fire. */
function fakeDock(): { dock: DockviewApi; change: (panel: string) => void } {
  let panels: string[] = [];
  let onLayout: (() => void) | null = null;
  const panel = (id: string) => ({
    id,
    group: { api: { location: { type: "grid" }, setSize: () => undefined }, panels: [] },
    api: { setActive: () => undefined, close: () => undefined },
  });
  const dock = {
    width: 0,
    height: 0,
    get panels() {
      return panels.map(panel);
    },
    get groups() {
      return [];
    },
    onDidLayoutChange: (cb: () => void) => {
      onLayout = cb;
      return { dispose: () => (onLayout = null) };
    },
    onDidMaximizedGroupChange: () => ({ dispose: () => undefined }),
    onDidAddGroup: () => ({ dispose: () => undefined }),
    onDidActivePanelChange: () => ({ dispose: () => undefined }),
    clear: () => {
      panels = [];
    },
    addPanel: ({ id }: { id: string }) => {
      if (!panels.includes(id)) panels.push(id);
      return panel(id);
    },
    getPanel: (id: string) => (panels.includes(id) ? panel(id) : undefined),
    hasMaximizedGroup: () => false,
    exitMaximizedGroup: () => undefined,
    updateOptions: () => undefined,
    toJSON: () => ({
      grid: { root: { type: "branch", data: [{ type: "leaf", data: { id: "g1", views: [...panels], activeView: panels[0] } }] }, width: 0, height: 0, orientation: "HORIZONTAL" },
      panels: Object.fromEntries(panels.map((p) => [p, { id: p, contentComponent: p, title: p }])),
    }),
    fromJSON: (json: { panels: Record<string, unknown> }) => {
      panels = Object.keys(json.panels);
    },
  };
  return {
    dock: dock as unknown as DockviewApi,
    change: (p) => {
      panels = panels.filter((x) => x !== p);
      onLayout?.();
    },
  };
}

afterEach(() => {
  detachDock();
  vi.useRealTimers();
  core.calls = [];
  core.failSaves = 0;
  core.failLists = 0;
  useLayoutStore.setState({ loaded: false });
});

const saves = () => core.calls.filter((m) => m === "ui.layoutsSave").length;

describe("layout autosave", () => {
  it("retries a save the core rejected", async () => {
    vi.useFakeTimers();
    const { dock, change } = fakeDock();
    await attachDock(dock);
    await vi.advanceTimersByTimeAsync(100); // the applied layout settles (baseline)
    core.failSaves = 1;
    change(dock.panels[0]!.id);
    await vi.advanceTimersByTimeAsync(1000);
    expect(saves()).toBe(1); // rejected
    await vi.advanceTimersByTimeAsync(6000);
    expect(saves()).toBe(2); // retried and stored
    await vi.advanceTimersByTimeAsync(10_000);
    expect(saves()).toBe(2); // nothing pending any more
  });

  it("reads the stored layouts again after a failed startup read and turns autosave on", async () => {
    vi.useFakeTimers();
    core.failLists = 1;
    const { dock } = fakeDock();
    await attachDock(dock);
    expect(useLayoutStore.getState().loaded).toBe(false);
    await vi.advanceTimersByTimeAsync(6000);
    expect(core.calls.filter((m) => m === "ui.layoutsList")).toHaveLength(2);
    expect(useLayoutStore.getState().loaded).toBe(true);
  });
});
