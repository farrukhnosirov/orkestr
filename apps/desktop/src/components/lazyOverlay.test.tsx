/** `lazyOverlay`: no code before the first open, then the real overlay stays mounted. */
import { act, cleanup, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { create } from "zustand";

import { lazyOverlay } from "./lazyOverlay";

const useOpenStore = create<{ open: boolean }>(() => ({ open: false }));

afterEach(() => {
  cleanup();
  useOpenStore.setState({ open: false });
});

describe("lazyOverlay", () => {
  it("loads on first open and keeps the overlay (and its state) mounted afterwards", async () => {
    let mounts = 0;
    function Dialog() {
      const open = useOpenStore((s) => s.open);
      const [mountId] = useState(() => ++mounts);
      return open ? <div role="dialog">dialog #{mountId}</div> : null;
    }
    const load = vi.fn(() => Promise.resolve(Dialog));
    const Overlay = lazyOverlay(load, () => useOpenStore((s) => s.open));
    render(<Overlay />);
    expect(load).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() => useOpenStore.setState({ open: true }));
    expect((await screen.findByRole("dialog")).textContent).toBe("dialog #1");
    expect(load).toHaveBeenCalledTimes(1);

    act(() => useOpenStore.setState({ open: false }));
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => useOpenStore.setState({ open: true }));
    // Same instance: no reload, no remount.
    expect(screen.getByRole("dialog").textContent).toBe("dialog #1");
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("renders at once when already open at mount", async () => {
    useOpenStore.setState({ open: true });
    const Overlay = lazyOverlay(() => Promise.resolve(() => <div role="dialog">open</div>), () => useOpenStore((s) => s.open));
    render(<Overlay />);
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });
});
