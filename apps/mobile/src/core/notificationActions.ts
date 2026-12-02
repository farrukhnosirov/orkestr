/**
 * Notification actions and background push (2.1, ADR-0037 addendum):
 *
 * - approval notifications carry Approve / Reject buttons. Reject never needs
 *   a step-up, and neither does approving a request below High risk: both are
 *   resolved in the background without opening the app. Approving a
 *   High/Critical request needs the biometric step-up, so that button opens
 *   the app on the approval and starts the confirmation there;
 * - a data-only native push (the phone chose a detailed lock screen) is
 *   decrypted in the background: the key of the paired core that sent it is
 *   found by trying each core's AES-GCM key, then a local notification with
 *   the real text and the action buttons is shown.
 *
 * Pure TS: the Expo layer (src/background.ts) only forwards task payloads.
 */
import type { PushPayload } from "@orkestr/protocol";

import type { LocalNotification } from "./adapters";
import type { MobileCore } from "./app";
import { isDangerous } from "./approvals";
import type { NotificationText } from "./push";

export const APPROVE_ACTION = "approve";
export const REJECT_ACTION = "reject";
/** Approve/Reject both handled in the background. */
export const APPROVAL_CATEGORY = "orkestr-approval";
/** Approve opens the app for the biometric step-up; Reject stays in the background. */
export const APPROVAL_STEPUP_CATEGORY = "orkestr-approval-stepup";

/** What the Expo layer registers with `setNotificationCategoryAsync`. */
export function notificationCategories(t: { approve: string; approveInApp: string; reject: string }) {
  return [
    {
      id: APPROVAL_CATEGORY,
      actions: [
        { identifier: APPROVE_ACTION, buttonTitle: t.approve, opensAppToForeground: false },
        { identifier: REJECT_ACTION, buttonTitle: t.reject, opensAppToForeground: false, isDestructive: true },
      ],
    },
    {
      id: APPROVAL_STEPUP_CATEGORY,
      actions: [
        { identifier: APPROVE_ACTION, buttonTitle: t.approveInApp, opensAppToForeground: true },
        { identifier: REJECT_ACTION, buttonTitle: t.reject, opensAppToForeground: false, isDestructive: true },
      ],
    },
  ];
}

/** Notification data of an approval (strings only: Android extras). */
export function approvalData(coreId: string, approvalId: string, stepUp: boolean): Record<string, string> {
  return { kind: "approval", coreId, approvalId, stepUp: stepUp ? "1" : "0" };
}

export function approvalCategory(stepUp: boolean): string {
  return stepUp ? APPROVAL_STEPUP_CATEGORY : APPROVAL_CATEGORY;
}

export type ActionOutcome =
  | { status: "resolved"; decision: "Approve" | "Reject"; approvalStatus: string }
  /** Approve needs biometrics: open the approval in the app. */
  | { status: "open_app"; coreId: string; approvalId: string }
  | { status: "ignored"; reason: string }
  | { status: "failed"; error: string };

/** Handled responses (the background task and the in-app listener can both see one). */
const handled = new Set<string>();

/**
 * Handles an Approve / Reject button press. `inForeground` is true when the
 * in-app listener got it (Approve on a step-up approval then just routes).
 */
export async function handleNotificationAction(
  core: MobileCore,
  r: { actionId: string; notificationId: string; data: Record<string, unknown> },
  text: NotificationText,
): Promise<ActionOutcome> {
  const { actionId, data } = r;
  if (actionId !== APPROVE_ACTION && actionId !== REJECT_ACTION) return { status: "ignored", reason: "not an approval action" };
  const coreId = typeof data.coreId === "string" ? data.coreId : null;
  const approvalId = typeof data.approvalId === "string" ? data.approvalId : null;
  if (!coreId || !approvalId) return { status: "ignored", reason: "no approval in the notification" };
  const key = `${r.notificationId}:${actionId}`;
  if (handled.has(key)) return { status: "ignored", reason: "already handled" };
  handled.add(key);

  const decision = actionId === APPROVE_ACTION ? "Approve" : "Reject";
  if (decision === "Approve" && data.stepUp === "1") return { status: "open_app", coreId, approvalId };

  try {
    if (!core.session) await core.restore();
    const client = await core.connections.get(coreId);
    const res = await client.call("approvals.resolve", { approvalId, decision });
    await core.o.notifier.dismiss?.(r.notificationId).catch(() => undefined);
    await core.o.notifier
      .show({ id: r.notificationId, title: "Orkestr", body: text.resolved?.(decision) ?? (decision === "Approve" ? "Approved" : "Rejected"), data: { kind: "resolved", coreId } })
      .catch(() => undefined);
    return { status: "resolved", decision, approvalStatus: res.approval.status };
  } catch (e) {
    const err = e as { code?: unknown; data?: { stepUpRequired?: unknown } };
    // The core asked for a step-up after all (risk raised, policy changed): open the app.
    if (err.code === "forbidden" && err.data?.stepUpRequired === true) {
      await core.o.notifier
        .show({
          id: r.notificationId,
          title: "Orkestr",
          body: text.needsApp?.() ?? "Open Orkestr to confirm with biometrics",
          data: approvalData(coreId, approvalId, true),
          categoryId: APPROVAL_STEPUP_CATEGORY,
        })
        .catch(() => undefined);
      return { status: "open_app", coreId, approvalId };
    }
    handled.delete(key); // a retry from the shade may work (network)
    return { status: "failed", error: typeof err.code === "string" ? err.code : e instanceof Error ? e.message : String(e) };
  }
}

/** The approval notification for a live event / decrypted push. */
export function approvalNotification(
  o: { coreId: string; approvalId: string; summary: string; stepUp: boolean; detailed: boolean },
  text: NotificationText,
): LocalNotification {
  return {
    id: `approval-${o.approvalId}`,
    title: "Orkestr",
    body: o.detailed ? o.summary : text.generic(),
    data: approvalData(o.coreId, o.approvalId, o.stepUp),
    categoryId: approvalCategory(o.stepUp),
  };
}

/** Same rule as the core (`approvals.resolve` needs a step-up for risk ≥ High) plus the danger guard. */
export function approvalNeedsStepUp(a: Parameters<typeof isDangerous>[0]): boolean {
  return isDangerous(a);
}

/** Pulls `{k, p}` out of an FCM data map (`p` may arrive as JSON text, the map itself as `dataString`). */
export function pushDataOf(raw: Record<string, unknown>): Record<string, unknown> | null {
  let d: unknown = raw;
  const inner = (raw as { data?: unknown }).data;
  if (inner && typeof inner === "object") d = inner;
  const ds = (d as { dataString?: unknown }).dataString;
  if (typeof ds === "string") {
    try {
      d = JSON.parse(ds);
    } catch {
      return null;
    }
  }
  const rec = d as Record<string, unknown>;
  return rec && (typeof rec.p === "string" || (typeof rec.n === "string" && typeof rec.c === "string")) ? rec : null;
}

/**
 * Decrypts a background push with the key of whichever paired core sent it
 * and shows the notification (real text when the user opted in, actions for
 * approvals). Returns what was shown, or `null` when no key opens it.
 */
export async function handleBackgroundPush(core: MobileCore, raw: Record<string, unknown>, text: NotificationText): Promise<LocalNotification | null> {
  const data = pushDataOf(raw);
  if (!data) return null;
  let payload: PushPayload | null = null;
  let coreId: string | null = null;
  for (const rec of await core.store.list()) {
    try {
      payload = await core.push.decrypt(rec.coreId, data);
      coreId = rec.coreId;
      break;
    } catch {
      /* not this core's key */
    }
  }
  if (!payload || !coreId) return null;
  const prefs = await core.push.prefs();
  const detailed = prefs.lockScreen === "detailed";
  let n: LocalNotification;
  if (payload.category === "approval" && payload.approvalId) {
    n = approvalNotification(
      { coreId, approvalId: payload.approvalId, summary: payload.detail ?? payload.body, stepUp: payload.stepUp !== false, detailed },
      text,
    );
  } else {
    n = {
      id: payload.eventId ? `push-${payload.eventId}` : `push-${Date.now()}`,
      title: "Orkestr",
      body: detailed ? (payload.body ? `${payload.title}: ${payload.body}` : payload.title) : text.generic(),
      data: { kind: payload.category, coreId },
    };
  }
  await core.o.notifier.show(n);
  return n;
}
