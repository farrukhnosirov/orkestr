// The toast column lives in <body> (above modal dialogs) and rises above the voice HUD when they overlap.
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { cornerLift, CornerStack } from "./CornerStack";

afterEach(cleanup);

describe("CornerStack", () => {
  it("renders the column into <body>, outside the isolated shell", () => {
    render(
      <div className="app" data-testid="shell">
        <CornerStack>
          <p>toast</p>
        </CornerStack>
      </div>,
    );
    const column = screen.getByText("toast").parentElement!;
    expect(column.classList.contains("app__corner")).toBe(true);
    expect(column.parentElement).toBe(document.body);
    expect(screen.getByTestId("shell").contains(column)).toBe(false);
  });

  it("lifts the column only when the HUD overlaps it horizontally", () => {
    const column = { left: 900, right: 1260, bottom: 760 };
    expect(cornerLift(column, null)).toBe(0);
    expect(cornerLift(column, { left: 300, right: 940, top: 600 })).toBe(168);
    expect(cornerLift(column, { left: 200, right: 840, top: 600 })).toBe(0);
  });
});
