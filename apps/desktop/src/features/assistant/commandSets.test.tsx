/** Settings → Assistant: built-in set names in the UI language, the step editor and the catalogue pages. */
import type { CommandSet, CommandSummary } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { method: string; params: Record<string, unknown> }[] = [];

const USER_SET: CommandSet = {
  id: "mine",
  name: "My set",
  description: "",
  enabled: true,
  builtin: false,
  commands: [
    {
      id: "c1",
      category: "custom",
      title: { en: "Two ifs", ru: "Two ifs" },
      phrases: ["two ifs"],
      safety: "Safe",
      steps: [
        { type: "If", condition: { type: "WindowExists", app: "first" }, then: [], otherwise: [] },
        { type: "If", condition: { type: "WindowExists", app: "second" }, then: [], otherwise: [] },
        { type: "MouseDrag" },
      ],
    },
  ],
} as unknown as CommandSet;

const row = (i: number): CommandSummary => ({ setId: "apps", commandId: `cmd-${i}`, title: `Command ${i}`, phrases: [`phrase ${i}`], safety: "Safe", category: "apps" }) as unknown as CommandSummary;

const fake = {
  call: vi.fn((method: string, params: Record<string, unknown>) => {
    calls.push({ method, params });
    switch (method) {
      case "computer.status":
        return Promise.resolve({ available: true, backend: "windows", catalogueCommands: 250, userCommands: 1, enabledSets: 2, running: 0, pending: 0, indexedApps: 1 });
      case "computer.listSets":
        return Promise.resolve({
          sets: [
            { id: "apps", name: "Apps", description: "Open, close, switch to, minimize, maximize, restart and show apps.", enabled: true, builtin: true, commandCount: 120 },
            { id: "mine", name: "My set", description: "", enabled: true, builtin: false, commandCount: 1 },
          ],
        });
      case "computer.getSet":
        return Promise.resolve({ set: USER_SET });
      case "computer.catalogue": {
        const offset = Number(params["offset"] ?? 0);
        const limit = Number(params["limit"] ?? 100);
        const total = 250;
        const commands = Array.from({ length: Math.max(0, Math.min(limit, total - offset)) }, (_, i) => row(offset + i));
        return Promise.resolve({ commands, total, categories: [{ category: "apps", count: total }] });
      }
      default:
        return Promise.resolve({});
    }
  }),
  subscribe: vi.fn(() => () => {}),
};

vi.mock("../../core/client", () => ({ getClient: () => fake, maybeClient: () => fake }));

import { applyLanguagePreference } from "../../i18n";
import { CommandSetsSection } from "./CommandSetsSection";

beforeEach(async () => {
  calls.length = 0;
  await act(async () => {
    await applyLanguagePreference("ru");
  });
});
afterEach(async () => {
  cleanup();
  await act(async () => {
    await applyLanguagePreference("en");
  });
});

describe("command sets", () => {
  it("shows the built-in sets in the UI language (user sets as written)", async () => {
    render(<CommandSetsSection />);
    expect(await screen.findByText(/Открыть, закрыть, переключиться/)).toBeTruthy();
    expect(screen.getByText("Приложения")).toBeTruthy();
    expect(screen.getByText("My set")).toBeTruthy();
    expect(screen.queryByText("Apps")).toBeNull();
  });

  it("pages through the whole catalogue", async () => {
    render(<CommandSetsSection />);
    await waitFor(() => expect(document.querySelectorAll(".as-cat__row")).toHaveLength(100), { timeout: 3000 });
    fireEvent.click(screen.getByRole("button", { name: "Показать ещё (100 из 250)" }));
    await waitFor(() => expect(document.querySelectorAll(".as-cat__row")).toHaveLength(200));
    expect(calls.filter((c) => c.method === "computer.catalogue").at(-1)?.params).toMatchObject({ offset: 100 });
    fireEvent.click(screen.getByRole("button", { name: "Показать ещё (200 из 250)" }));
    await waitFor(() => expect(document.querySelectorAll(".as-cat__row")).toHaveLength(250));
    expect(screen.queryByRole("button", { name: /Показать ещё/ })).toBeNull();
  });

  it("step editor: a moved step keeps its own JSON; an optional choice left empty shows empty", async () => {
    await act(async () => {
      await applyLanguagePreference("en");
    });
    render(<CommandSetsSection />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Edit" }))[0] as HTMLElement);
    const conditions = () => screen.getAllByRole("textbox", { name: "condition (JSON)" }).map((e) => (e as HTMLTextAreaElement).value);
    await waitFor(() => expect(conditions()).toHaveLength(2));
    expect(conditions()[0]).toContain("first");
    // Move the first If down: each row now shows the step that is in it.
    fireEvent.click(screen.getAllByRole("button", { name: "Move down" })[0] as HTMLElement);
    expect(conditions()[0]).toContain("second");
    expect(conditions()[1]).toContain("first");
    // Leaving the field without a change writes nothing into the other step.
    fireEvent.blur(screen.getAllByRole("textbox", { name: "condition (JSON)" })[0] as HTMLElement);
    expect(conditions()[0]).toContain("second");
    const direction = screen.getByRole("combobox", { name: "direction" }) as HTMLSelectElement;
    expect(direction.value).toBe("");
  });
});
