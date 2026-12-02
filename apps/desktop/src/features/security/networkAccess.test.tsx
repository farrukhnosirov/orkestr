/** Settings → Security & permissions → Agent internet access (ADR-0059) and the approval card's "allow this domain". */
import type { Approval, NetworkPolicy } from "@orkestr/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const P1 = "0190f0b0-0000-7000-8000-000000000001";
const calls: { method: string; params: unknown }[] = [];
let policy: NetworkPolicy = { mode: "Off", domains: [] };
let networkToolsDisabled = false;

const fakeClient = {
  state: "open",
  call: vi.fn((method: string, params: unknown) => {
    calls.push({ method, params });
    if (method === "permissions.getNetworkPolicy") return Promise.resolve({ projectId: P1, policy, networkToolsDisabled });
    if (method === "permissions.setNetworkPolicy") {
      const p = (params as { policy: NetworkPolicy }).policy;
      if (p.domains.some((d) => d.includes(".*."))) return Promise.reject(new Error("`a.*.com`: a wildcard is only allowed as a leading `*.`"));
      // The core normalizes (lowercase, deduplicated).
      policy = { mode: p.mode, domains: [...new Set(p.domains.map((d) => d.trim().toLowerCase()))] };
      return Promise.resolve({ projectId: P1, policy, networkToolsDisabled });
    }
    if (method === "approvals.list") return Promise.resolve({ approvals: [] });
    return Promise.resolve({});
  }),
  subscribe: vi.fn(() => () => undefined),
  onStateChange: vi.fn(() => () => undefined),
};

vi.mock("../../core/client", () => ({
  maybeClient: () => fakeClient,
  getClient: () => fakeClient,
  openProject: vi.fn(),
}));

const { i18n } = await import("../../i18n");
const { useAppStore } = await import("../../store/app");
const { useSecurityStore } = await import("./store");
const { EMPTY_FLAGS } = await import("./logic");
const { NetworkAccessSettings, domainInputError, NETWORK_MODES } = await import("./NetworkAccess");
const { ApprovalsDrawer } = await import("./ApprovalsInbox");
const { approvalReason, approvalSummary } = await import("../../lib/coreText");

function webApproval(): Approval {
  return {
    id: "0190f0b0-0000-7000-8000-0000000000aa",
    projectId: P1,
    taskId: null,
    agentId: "0190f0b0-0000-7000-8000-00000000abcd",
    toolCallId: null,
    capability: "Network",
    actionSummary: "Researcher #1 wants to web_fetch https://go2rtc.org/",
    risk: "Medium",
    reason: "`go2rtc.org` is not yet allowed for this project's agents (internet access: Ask)",
    status: "Pending",
    requestedAt: "2026-12-02T10:00:00Z",
    expiresAt: null,
    resolvedAt: null,
    resolvedBy: null,
    resolutionNote: null,
    commandPreview: '{"url":"https://go2rtc.org/"}',
    danger: null,
    networkDomain: "go2rtc.org",
  };
}

describe("agent internet access", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("en");
    calls.length = 0;
    policy = { mode: "Off", domains: [] };
    networkToolsDisabled = false;
    useAppStore.setState((s) => ({ connection: { ...s.connection, state: "open" } }));
    useSecurityStore.setState({ flags: EMPTY_FLAGS, pending: [], pendingLoaded: true, pendingError: null, inboxOpen: false });
  });
  afterEach(() => cleanup());

  it("validates domain input like the core's basic rules", () => {
    expect(NETWORK_MODES).toEqual(["Off", "Ask", "Allowlist", "All"]);
    expect(domainInputError("github.com")).toBeNull();
    expect(domainInputError("*.githubusercontent.com")).toBeNull();
    expect(domainInputError("  ")).toBe("empty");
    expect(domainInputError("git hub.com")).toBe("spaces");
    expect(domainInputError("a.*.com")).toBe("wildcard");
  });

  it("shows Off by default and switches modes through the core", async () => {
    render(<NetworkAccessSettings projectId={P1} />);
    const off = await screen.findByRole("radio", { name: /^Off/ });
    expect(off.getAttribute("aria-checked")).toBe("true");
    // Off: no domain editor.
    expect(screen.queryByRole("form", { name: "Add an allowed domain" })).toBeNull();
    fireEvent.click(screen.getByRole("radio", { name: /^Allowlist/ }));
    await waitFor(() => expect(screen.getByRole("radio", { name: /^Allowlist/ }).getAttribute("aria-checked")).toBe("true"));
    expect(calls.find((c) => c.method === "permissions.setNetworkPolicy")?.params).toEqual({
      projectId: P1,
      policy: { mode: "Allowlist", domains: [] },
    });
    expect(screen.getByText(/The allowlist is empty/)).toBeTruthy();
  });

  it("adds and removes allowlisted domains; shows the core's validation error", async () => {
    policy = { mode: "Allowlist", domains: ["github.com"] };
    render(<NetworkAccessSettings projectId={P1} />);
    const input = await screen.findByPlaceholderText("github.com or *.githubusercontent.com");
    fireEvent.change(input, { target: { value: "*.GitHubUserContent.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Add domain" }));
    await screen.findByText("*.githubusercontent.com");
    expect(policy.domains).toEqual(["github.com", "*.githubusercontent.com"]);
    // Client-side check.
    fireEvent.change(input, { target: { value: "git hub.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Add domain" }));
    expect((await screen.findByRole("alert")).textContent).toContain("no spaces");
    // Core-side refusal is shown.
    fireEvent.change(input, { target: { value: "x.*.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Add domain" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("wildcard"));
    // Remove.
    fireEvent.click(screen.getByRole("button", { name: "Remove github.com" }));
    await waitFor(() => expect(screen.queryByText("github.com")).toBeNull());
    expect(policy.domains).toEqual(["*.githubusercontent.com"]);
  });

  it("warns when the emergency switch overrides the policy and speaks Russian", async () => {
    networkToolsDisabled = true;
    policy = { mode: "All", domains: [] };
    await i18n.changeLanguage("ru");
    render(<NetworkAccessSettings projectId={P1} />);
    expect(await screen.findByText(/аварийным переключателем/)).toBeTruthy();
    expect(screen.getByRole("radio", { name: /^Все сайты/ }).getAttribute("aria-checked")).toBe("true");
  });

  it("shows the manager's request and the policy's reasons in the UI language", async () => {
    const summary = 'Change agent internet access of "Cams" to Allowlist (github.com, go2rtc.org)';
    expect(approvalSummary(summary)).toBe("Change agent internet access of “Cams” to Allowlist (github.com, go2rtc.org)");
    await i18n.changeLanguage("ru");
    expect(approvalSummary(summary)).toBe("Изменить доступ агентов «Cams» в интернет: Белый список (github.com, go2rtc.org)");
    expect(approvalReason("`go2rtc.org` is not yet allowed for this project's agents (internet access: Ask)")).toContain("go2rtc.org ещё не разрешён");
    expect(approvalReason("web search (internet access: Ask)")).toBe("Веб-поиск (доступ в интернет: «Спрашивать»)");
  });

  it("an agent's web approval can allow the domain for the project", async () => {
    act(() => {
      useSecurityStore.getState().setPending([webApproval()]);
      useSecurityStore.getState().setInboxOpen(true);
    });
    render(<ApprovalsDrawer />);
    const remember = screen.getByRole("checkbox", { name: /Also allow go2rtc.org for this project/ });
    fireEvent.click(remember);
    fireEvent.click(screen.getByRole("button", { name: "Approve" }));
    await waitFor(() => expect(calls.some((c) => c.method === "approvals.resolve")).toBe(true));
    expect(calls.find((c) => c.method === "approvals.resolve")?.params).toEqual({
      approvalId: webApproval().id,
      decision: "Approve",
      allowDomain: true,
    });
  });
});
