// A crash in one panel must not unmount the window: the panel shows a
// fallback with "Reload panel", which mounts it again.
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { PanelBoundary } from "./CrashFallback";

afterEach(cleanup);

let explode = true;
function Fragile() {
  if (explode) throw new Error("boom");
  return <p>panel body</p>;
}

describe("PanelBoundary", () => {
  it("contains the crash to the panel and reloads it on request", () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => undefined);
    explode = true;
    render(
      <div>
        <p>other panel</p>
        <PanelBoundary panelId="probe" title="Probe">
          <Fragile />
        </PanelBoundary>
      </div>,
    );
    expect(screen.getByText("other panel")).toBeTruthy();
    const reload = screen.getByRole("button");
    explode = false;
    fireEvent.click(reload);
    expect(screen.getByText("panel body")).toBeTruthy();
    quiet.mockRestore();
  });

  it("a new reset key (another project) remounts a crashed panel", () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => undefined);
    explode = true;
    const { rerender } = render(
      <PanelBoundary panelId="probe" title="Probe" resetKey="p1">
        <Fragile />
      </PanelBoundary>,
    );
    expect(screen.queryByText("panel body")).toBeNull();
    explode = false;
    rerender(
      <PanelBoundary panelId="probe" title="Probe" resetKey="p2">
        <Fragile />
      </PanelBoundary>,
    );
    expect(screen.getByText("panel body")).toBeTruthy();
    quiet.mockRestore();
  });
});
