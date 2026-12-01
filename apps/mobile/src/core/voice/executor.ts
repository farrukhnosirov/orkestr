/**
 * Mobile voice: recording → `voice.transcribe` (core cloud STT) → shared
 * intent parser (`@orkestr/client` voice) → RPC. Anything unrecognised goes
 * to the AI Manager. State-changing intents need `confirm` (except the
 * emergency stop, which runs at once — §52).
 */
import { type Intent, type IntentContext, needsConfirmation, parseIntent } from "@orkestr/client";
import type { Approval } from "@orkestr/protocol";

import type { Recording } from "../adapters";
import { type StepUpProvider, resolveWithStepUp } from "../approvals";
import type { RemoteClient } from "../connection";
import { moduleDisabledCode } from "../modules";

/**
 * A spoken/displayed reply as an i18n key (`voice.<key>`) with values, so the
 * UI says it in the interface language. `reply` keeps an English rendering
 * for logs and the Node acceptance script.
 */
export type VoiceMessage =
  | { key: "stoppedAll"; values: { count: number } }
  | { key: "stoppedProject"; values: { count: number; project: string } }
  | { key: "approvalResolved"; values: { status: Approval["status"]; summary: string } }
  | { key: "projectStatus"; values: { project: string; agents: number; tasks: number; approvals: number } }
  | { key: "agentStatus"; values: { agent: string; state: string; activity: string | null } };

export type VoiceOutcome =
  | { status: "ok"; intent: Intent; reply: string; message?: VoiceMessage; data?: unknown }
  | { status: "needsConfirmation"; intent: Intent }
  | { status: "cancelled"; intent: Intent }
  | { status: "navigate"; intent: Intent; screen: string }
  | { status: "unsupported"; intent: Intent }
  | { status: "failed"; intent: Intent; error: string };

/** What a confirmation is about: for approve/reject, the exact request that would be resolved. */
export interface ConfirmDetail {
  approval?: Approval;
}

export interface ExecuteOptions {
  /** Asked for stop/approve/reject; absent → `needsConfirmation` is returned and nothing runs. */
  confirm?: (intent: Intent, detail: ConfirmDetail) => Promise<boolean>;
  /** Step-up for voice approve/reject of dangerous approvals. */
  stepUp?: StepUpProvider;
}

function english(m: VoiceMessage): string {
  switch (m.key) {
    case "stoppedAll":
      return `Stopped ${m.values.count} agents.`;
    case "stoppedProject":
      return `Stopped ${m.values.count} agents in ${m.values.project}.`;
    case "approvalResolved":
      return `${m.values.status}: ${m.values.summary}`;
    case "projectStatus":
      return `${m.values.project}: ${m.values.agents} agents active, ${m.values.tasks} tasks running, ${m.values.approvals} approvals pending.`;
    case "agentStatus":
      return `${m.values.agent}: ${m.values.state}${m.values.activity ? ` — ${m.values.activity}` : ""}`;
  }
}

const ok = (intent: Intent, message: VoiceMessage, data: unknown): VoiceOutcome => ({ status: "ok", intent, reply: english(message), message, data });

/**
 * The approval a voice approve/reject targets. Without an id it must be the
 * only pending request: with several, a spoken "approve" is ambiguous and
 * nothing is resolved (the user picks one on the Approvals screen).
 */
async function approvalTarget(client: RemoteClient, intent: { approvalId?: string }): Promise<Approval | "none" | "ambiguous"> {
  if (intent.approvalId) return (await client.call("approvals.get", { approvalId: intent.approvalId })).approval;
  const pending = (await client.call("approvals.list", { status: "Pending", limit: 2 })).approvals;
  if (pending.length > 1) return "ambiguous";
  return pending[0] ?? "none";
}

/** Context for the parser from the core (project + agent names). */
export async function loadIntentContext(client: RemoteClient, activeProjectId: string | null): Promise<IntentContext> {
  const [p, a] = await Promise.all([
    client.call("projects.list", {}).catch(() => ({ projects: [] })),
    client.call("agents.list", { activeOnly: true }).catch(() => ({ agents: [] })),
  ]);
  return {
    projects: p.projects.map((x) => ({ id: x.id, name: x.name })),
    agents: a.agents.map((x) => ({ id: x.id, name: x.name, projectId: x.projectId })),
    activeProjectId,
  };
}

const errCode = (e: unknown) => {
  const disabled = moduleDisabledCode(e);
  if (disabled) return disabled;
  const c = (e as { code?: unknown } | null)?.code;
  return typeof c === "string" ? c : e instanceof Error ? e.message : "internal";
};

export async function executeIntent(client: RemoteClient, intent: Intent, ctx: IntentContext, o: ExecuteOptions = {}): Promise<VoiceOutcome> {
  const confirm = o.confirm;
  if (needsConfirmation(intent) && !confirm) return { status: "needsConfirmation", intent };
  try {
    switch (intent.kind) {
      case "empty":
        return { status: "unsupported", intent };
      case "stopAll":
      case "emergencyStop": {
        if (intent.kind === "stopAll" && !(await confirm?.(intent, {}))) return { status: "cancelled", intent };
        const r = await client.call("emergency.stopAll", {});
        return ok(intent, { key: "stoppedAll", values: { count: r.agentsStopped } }, r);
      }
      case "stopProject": {
        if (!intent.project) return { status: "failed", intent, error: "project_not_found" };
        if (!(await confirm?.(intent, {}))) return { status: "cancelled", intent };
        const r = await client.call("emergency.stopProject", { projectId: intent.project.id });
        return ok(intent, { key: "stoppedProject", values: { count: r.agentsStopped, project: intent.project.name } }, r);
      }
      case "approve":
      case "reject": {
        const target = await approvalTarget(client, intent);
        if (target === "none") return { status: "failed", intent, error: "no_pending_approval" };
        if (target === "ambiguous") return { status: "failed", intent, error: "ambiguous_approval" };
        // The confirmation names the exact request; "yes" resolves only that one.
        const bound: Intent = { kind: intent.kind, approvalId: target.id };
        if (!(await confirm?.(bound, { approval: target }))) return { status: "cancelled", intent: bound };
        const params = { approvalId: target.id, decision: intent.kind === "approve" ? ("Approve" as const) : ("Reject" as const) };
        const a = o.stepUp ? await resolveWithStepUp(client, params, o.stepUp) : (await client.call("approvals.resolve", params)).approval;
        return ok(bound, { key: "approvalResolved", values: { status: a.status, summary: a.actionSummary } }, a);
      }
      case "projectStatus": {
        const pid = intent.project?.id ?? ctx.activeProjectId;
        const snap = await client.call("dashboard.snapshot", {});
        const p = snap.projects.find((x) => x.projectId === pid);
        if (!p) return { status: "failed", intent, error: "project_not_found" };
        return ok(intent, { key: "projectStatus", values: { project: p.name, agents: p.activeAgents, tasks: p.runningTasks, approvals: p.pendingApprovals } }, p);
      }
      case "agentStatus": {
        if (!intent.agent) return { status: "failed", intent, error: "agent_not_found" };
        const r = await client.call("agents.get", { agentId: intent.agent.id });
        return ok(intent, { key: "agentStatus", values: { agent: r.agent.name, state: r.agent.state, activity: r.agent.activity ?? null } }, r.agent);
      }
      case "openPanel":
        return { status: "navigate", intent, screen: intent.panel };
      case "showBuildErrors":
      case "switchProject":
      case "runQa":
      case "dnd":
        return { status: "unsupported", intent };
      case "askManager": {
        const pid = ctx.activeProjectId ?? ctx.projects[0]?.id;
        if (!pid) return { status: "failed", intent, error: "project_not_found" };
        const r = await client.call("manager.chat", { projectId: pid, text: intent.text });
        return { status: "ok", intent, reply: "", data: r };
      }
    }
  } catch (e) {
    return { status: "failed", intent, error: errCode(e) };
  }
}

/** Text (typed or transcribed) → intent → RPC. */
export function executeTranscript(client: RemoteClient, text: string, ctx: IntentContext, o: ExecuteOptions = {}): Promise<VoiceOutcome> {
  return executeIntent(client, parseIntent(text, ctx), ctx, o);
}

/**
 * Sends a recording to `voice.transcribe`. Errors (no consent, no STT
 * provider configured) propagate with the core's code — never a fake text.
 */
export async function transcribe(client: RemoteClient, rec: Recording, language?: string): Promise<string> {
  const r = await client.call("voice.transcribe", {
    audioBase64: rec.base64,
    mimeType: rec.mimeType,
    ...(language ? { language } : {}),
  });
  return r.text;
}
