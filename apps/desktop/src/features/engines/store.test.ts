// A «re-check» (load(true)) asked for while a plain load runs is queued, not dropped.
import { describe, expect, it, vi } from "vitest";

const calls: unknown[] = [];
let release: (() => void) | null = null;
const fake = {
  call: vi.fn((_method: string, params: unknown) => {
    calls.push(params);
    if (calls.length === 1) return new Promise((resolve) => (release = () => resolve({ config: null })));
    return Promise.resolve({ config: null });
  }),
};
vi.mock("../../core/client", () => ({ getClient: () => fake, maybeClient: () => fake }));

import { useEnginesStore } from "./store";

describe("engines store", () => {
  it("runs a refresh requested during a load right after it", async () => {
    const first = useEnginesStore.getState().load();
    const second = useEnginesStore.getState().load(true);
    await second;
    expect(calls).toEqual([{}]);
    release?.();
    await first;
    expect(calls).toEqual([{}, { refresh: true }]);
    expect(useEnginesStore.getState().loading).toBe(false);
  });
});
