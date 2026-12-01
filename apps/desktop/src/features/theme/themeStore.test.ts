// @vitest-environment jsdom
// The palette lists the built-in themes before the theme library loaded: picking one must work then too.
import type { UiConfig } from "@orkestr/protocol";
import { describe, expect, it, vi } from "vitest";

const calls: { method: string; params: unknown }[] = [];
const fake = {
  call: vi.fn(async (method: string, params: { config?: UiConfig }) => {
    calls.push({ method, params });
    if (method === "ui.getConfig") return { config: { theme: { id: "nebula" } } as unknown as UiConfig, version: 1, scope: "Global", contrast: [] };
    if (method === "ui.setConfig") return { config: params.config, version: 2, scope: "Global", contrast: [] };
    throw new Error(`unexpected ${method}`);
  }),
  subscribe: () => () => undefined,
};
vi.mock("../../core/client", () => ({ getClient: () => fake, maybeClient: () => fake }));

import { useThemeStore } from "./themeStore";

describe("selectTheme", () => {
  it("selects a built-in theme before the library and the config are loaded", async () => {
    useThemeStore.setState({ themes: [], config: null });
    expect(await useThemeStore.getState().selectTheme("carbon")).toBe(true);
    expect(calls.map((c) => c.method)).toEqual(["ui.getConfig", "ui.setConfig"]);
    expect(useThemeStore.getState().config?.theme.id).toBe("carbon");
  });
});
