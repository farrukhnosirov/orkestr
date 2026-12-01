/** Assistant / Orchestra window geometry: a remembered position is used only when it is on a monitor. */
import { describe, expect, it } from "vitest";

import { onSomeMonitor } from "./windowMode";

const MAIN = { x: 0, y: 0, width: 1920, height: 1040 };
const RIGHT = { x: 1920, y: 0, width: 2560, height: 1400 };

describe("onSomeMonitor", () => {
  it("keeps a window whose title bar is on a monitor", () => {
    expect(onSomeMonitor({ x: 100, y: 100, width: 460, height: 680 }, [MAIN])).toBe(true);
    expect(onSomeMonitor({ x: 2000, y: 50, width: 460, height: 680 }, [MAIN, RIGHT])).toBe(true);
    // Mostly off the left edge, but the title bar is still reachable.
    expect(onSomeMonitor({ x: -300, y: 10, width: 460, height: 680 }, [MAIN])).toBe(true);
  });

  it("rejects a position on a monitor that is gone (or off every screen)", () => {
    expect(onSomeMonitor({ x: 2000, y: 50, width: 460, height: 680 }, [MAIN])).toBe(false);
    expect(onSomeMonitor({ x: 100, y: -900, width: 460, height: 680 }, [MAIN])).toBe(false);
    expect(onSomeMonitor({ x: 1900, y: 100, width: 460, height: 680 }, [MAIN])).toBe(false); // only 20 px left on screen
  });

  it("assumes yes when the monitors are unknown", () => {
    expect(onSomeMonitor({ x: 5000, y: 5000, width: 460, height: 680 }, [])).toBe(true);
  });
});
