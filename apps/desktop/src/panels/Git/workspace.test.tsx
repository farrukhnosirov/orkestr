/**
 * Git workspace: a failed `vcs.status` keeps the worktree unless it is gone,
 * an older status answer never overwrites a newer one, and the commit
 * message survives switching tabs.
 */
import { OrkestrError } from "@orkestr/client";
import type { Project, RepoStatus, StatusEntry } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const P = "0190f0b0-0000-7000-8000-0000000000c1";
const calls: { method: string; params: Record<string, unknown> }[] = [];
const handlers = new Map<string, (params: Record<string, unknown>) => unknown>();

vi.mock("../../core/client", () => ({
  maybeClient: () => null,
  getClient: () => ({
    call: (method: string, params: Record<string, unknown>) => {
      calls.push({ method, params });
      const h = handlers.get(method);
      if (!h) return Promise.reject(new Error(`unexpected ${method}`));
      try {
        return Promise.resolve(h(params));
      } catch (e) {
        return Promise.reject(e);
      }
    },
  }),
}));

const { i18n } = await import("../../i18n");
const { useAppStore } = await import("../../store/app");
const { useGitUi } = await import("./state");
const { default: GitPanel } = await import("./index");

function entry(path: string, index: StatusEntry["index"], worktree: StatusEntry["worktree"]): StatusEntry {
  return { path, origPath: null, index, worktree, conflict: null, submodule: false };
}

function status(entries: StatusEntry[]): RepoStatus {
  return {
    isRepo: true,
    gitVersion: "2.45",
    root: "C:/work/app",
    branch: "main",
    head: "abc",
    detached: false,
    upstream: null,
    ahead: 0,
    behind: 0,
    entries,
    mergeInProgress: false,
    rebaseInProgress: false,
    clean: entries.length === 0,
  };
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  calls.length = 0;
  handlers.clear();
  useAppStore.setState({
    projects: [{ id: P, name: "App", rootPath: "C:/work/app", archived: false } as unknown as Project],
    activeProjectId: P,
    connection: { ...useAppStore.getState().connection, state: "open" },
  });
  useGitUi.setState({ tab: "changes", worktrees: {}, intent: null, commitDrafts: {} });
  handlers.set("vcs.log", () => ({ commits: [], hasMore: false }));
});
afterEach(() => cleanup());

describe("Git workspace", () => {
  it("keeps the worktree on a transient status error and leaves it only when it is gone", async () => {
    useGitUi.setState({ worktrees: { [P]: "C:/work/app-wt" } });
    handlers.set("vcs.status", () => {
      throw new OrkestrError("internal", "git is busy");
    });
    render(<GitPanel projectId={P} />);
    await waitFor(() => expect(calls.some((c) => c.method === "vcs.status")).toBe(true));
    await screen.findByText(/git is busy/);
    expect(useGitUi.getState().worktrees[P]).toBe("C:/work/app-wt");

    handlers.set("vcs.status", (p) => {
      if (p.worktree) throw new OrkestrError("not_found", "C:/work/app-wt is not a worktree of this project's repository");
      return status([]);
    });
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(useGitUi.getState().worktrees[P]).toBeNull());
  });

  it("an older status answer does not overwrite the status returned by «Stage»", async () => {
    const before = status([entry("a.ts", "Unmodified", "Modified")]);
    const after = status([entry("a.ts", "Modified", "Unmodified")]);
    handlers.set("vcs.status", () => before);
    render(<GitPanel projectId={P} />);
    await screen.findByText("1 changed");
    let release: (st: RepoStatus) => void = () => undefined;
    handlers.set("vcs.status", () => new Promise<RepoStatus>((r) => (release = r)));
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    handlers.set("vcs.stage", () => after);
    fireEvent.click(screen.getAllByRole("button", { name: "Stage" })[0] as HTMLElement);
    await screen.findByText("1 staged");
    await act(async () => release(before));
    expect(screen.getByText("1 staged")).toBeTruthy();
    expect(screen.queryByText("1 changed")).toBeNull();
  });

  it("keeps the commit message when switching tabs", async () => {
    handlers.set("vcs.status", () => status([entry("a.ts", "Modified", "Unmodified")]));
    render(<GitPanel projectId={P} />);
    const box = (await screen.findByLabelText("Commit message")) as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "Fix the login" } });
    fireEvent.click(screen.getByRole("tab", { name: "History" }));
    fireEvent.click(screen.getByRole("tab", { name: "Changes" }));
    expect(((await screen.findByLabelText("Commit message")) as HTMLTextAreaElement).value).toBe("Fix the login");
  });
});
