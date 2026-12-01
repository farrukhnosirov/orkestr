// The toast column is capped, but a critical toast (no timeout) is never pushed out by routine ones.
import type { NotificationLevel } from "@orkestr/protocol";
import { describe, expect, it } from "vitest";

import type { AppNotification } from "./fromEvent";
import { addToast, MAX_TOASTS } from "./notificationsStore";

const n = (id: string, level: NotificationLevel): AppNotification => ({
  id,
  ts: "2026-12-01T00:00:00Z",
  level,
  title: id,
  body: "",
  projectId: null,
  source: "local",
  read: false,
});

describe("toast queue", () => {
  it("drops the least important, oldest toast when full", () => {
    let list: AppNotification[] = [n("crit", "Critical")];
    for (const id of ["a", "b", "c", "d", "e"]) list = addToast(list, n(id, "Info"));
    expect(list).toHaveLength(MAX_TOASTS);
    expect(list.map((x) => x.id)).toEqual(["crit", "c", "d", "e"]);
  });

  it("a routine toast does not displace more important ones", () => {
    let list: AppNotification[] = [];
    for (const id of ["e1", "e2", "e3", "e4"]) list = addToast(list, n(id, "Error"));
    list = addToast(list, n("info", "Info"));
    expect(list.map((x) => x.id)).toEqual(["e1", "e2", "e3", "e4"]);
  });
});
