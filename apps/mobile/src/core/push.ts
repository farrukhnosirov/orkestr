/**
 * Mobile notifications (ADR-0037):
 * - native push: register the FCM/APNs token with a fresh 32-byte AES-256-GCM
 *   key (kept in SecureKV) via `push.registerNative`; incoming payloads are
 *   decrypted with `decryptNativePush`;
 * - while connected: events of the enabled categories arriving over E2E
 *   (approvals, task completed/blocked, build/test failures, budget) raise a
 *   local notification (works without Firebase, e.g. on the emulator).
 * Tapping a notification routes to the approval (`routeForNotification`).
 */
import { type Bytes, b64uDecode, b64uEncode, decryptNativePush, remoteCrypto } from "@orkestr/client";
import type { Event, PushLockScreen, PushPayload } from "@orkestr/protocol";

import type { LocalNotification, Notifier, SecureKV } from "./adapters";
import { isDangerous } from "./approvals";
import type { RemoteClient } from "./connection";
import { kvKey } from "./keys";
import { approvalNotification } from "./notificationActions";

export const PUSH_CATEGORIES = ["approval", "taskCompleted", "taskBlocked", "buildFailed", "testFailed", "budget"] as const;
export type PushCategory = (typeof PUSH_CATEGORIES)[number];

export interface PushPrefs {
  categories: PushCategory[];
  lockScreen: PushLockScreen;
}

export const DEFAULT_PUSH_PREFS: PushPrefs = { categories: [...PUSH_CATEGORIES], lockScreen: "generic" };

export type RegisterResult =
  | { status: "registered"; id: string; deliverable: boolean; transport: "fcm" | "apns" }
  | { status: "unavailable"; reason: "no_token" | "permission" };

/** Where a tapped notification leads. */
export type NotificationRoute =
  | { screen: "ApprovalDetail"; coreId: string; approvalId: string; autoApprove?: boolean }
  | { screen: "Approvals"; coreId: string }
  | { screen: "Home"; coreId?: string };

const keyName = (coreId: string) => kvKey("push", coreId, "key");
const PREFS = "push.prefs";

/** Notification wording in the interface language (the app plugs in i18n). */
export interface NotificationText {
  /** Lock-screen-safe text used unless the user opted into details. */
  generic(): string;
  /** Short name of a category ("Task completed", …). */
  category(c: PushCategory): string;
  /** Replaces an approval notification after its button was handled ("Approved"). */
  resolved?(decision: "Approve" | "Reject"): string;
  /** Approve from the notification turned out to need biometrics. */
  needsApp?(): string;
}

const CATEGORY_EN: Record<PushCategory, string> = {
  approval: "Approval needed",
  taskCompleted: "Task completed",
  taskBlocked: "Task needs attention",
  buildFailed: "Build failed",
  testFailed: "Tests failed",
  budget: "Budget threshold reached",
};

/** English wording (tests, the Node acceptance script). */
export const ENGLISH_NOTIFICATION_TEXT: NotificationText = {
  generic: () => "Action needed",
  category: (c) => CATEGORY_EN[c],
  resolved: (d) => (d === "Approve" ? "Approved" : "Rejected"),
  needsApp: () => "Open Orkestr to confirm with biometrics",
};

/** What a live event notifies about (same triggers as the core's push, `remote/push.rs`). */
export interface EventTrigger {
  category: PushCategory;
  /** Detail shown only with lock-screen details on. */
  detail: string;
  /** Stable id: a repeated trigger replaces the earlier notification. */
  key: string;
}

export function triggerFor(event: Event): EventTrigger | null {
  switch (event.kind) {
    case "ApprovalRequested":
      return { category: "approval", detail: event.payload.approval.actionSummary, key: `approval-${event.payload.approval.id}` };
    case "TaskStatusChanged": {
      const p = event.payload;
      const key = `task-${p.taskId}`;
      if (p.to === "Completed") return { category: "taskCompleted", detail: p.reason ?? "", key };
      // Waiting for an approval: the approval notification (with its buttons) says it already.
      if (p.reason === "awaiting_approval") return null;
      if (p.to === "Blocked" || p.to === "Waiting") return { category: "taskBlocked", detail: p.reason ?? "", key };
      return null;
    }
    case "BuildFailed":
      return { category: "buildFailed", detail: event.payload.summary, key: `build-${event.payload.buildId}` };
    case "TestRunFinished":
      return event.payload.failed > 0 ? { category: "testFailed", detail: event.payload.summary, key: `tests-${event.payload.runId}` } : null;
    case "BudgetThreshold":
      return { category: "budget", detail: `${event.payload.scope}: ${Math.round(event.payload.fraction * 100)}%`, key: `budget-${event.payload.scope}` };
    default:
      return null;
  }
}

export class PushManager {
  constructor(
    private readonly kv: SecureKV,
    private readonly notifier: Notifier,
    private readonly text: NotificationText = ENGLISH_NOTIFICATION_TEXT,
  ) {}

  async prefs(): Promise<PushPrefs> {
    const raw = await this.kv.get(PREFS);
    return raw ? { ...DEFAULT_PUSH_PREFS, ...(JSON.parse(raw) as Partial<PushPrefs>) } : DEFAULT_PUSH_PREFS;
  }

  async setPrefs(p: PushPrefs): Promise<void> {
    await this.kv.set(PREFS, JSON.stringify(p));
  }

  /**
   * Registers this device's native token with the core. Without push
   * credentials in the build (no google-services.json) nothing is registered
   * and the UI shows "push unavailable on this build".
   */
  async registerNative(client: RemoteClient, coreId: string, opts: { reuseKey?: boolean } = {}): Promise<RegisterResult> {
    if (!(await this.notifier.requestPermission())) return { status: "unavailable", reason: "permission" };
    const tok = await this.notifier.nativeToken();
    if (!tok) return { status: "unavailable", reason: "no_token" };
    const key = (opts.reuseKey ? await this.payloadKey(coreId) : null) ?? remoteCrypto().randomBytes(32);
    await this.kv.set(keyName(coreId), b64uEncode(key));
    const prefs = await this.prefs();
    const r = await client.call("push.registerNative", {
      transport: tok.transport,
      token: tok.token,
      key: b64uEncode(key),
      categories: prefs.categories,
      lockScreen: prefs.lockScreen,
    });
    return { status: "registered", id: r.id, deliverable: r.deliverable, transport: tok.transport };
  }

  /** True once this phone registered native push with `coreId`. */
  async isRegistered(coreId: string): Promise<boolean> {
    return (await this.kv.get(keyName(coreId))) !== null;
  }

  /**
   * Sends the current categories / lock-screen choice to a core this phone
   * is registered with (the core filters native pushes by them). Keeps the
   * payload key, so pushes already on the way still decrypt.
   */
  async syncPrefs(client: RemoteClient, coreId: string): Promise<RegisterResult | null> {
    if (!(await this.isRegistered(coreId))) return null;
    return this.registerNative(client, coreId, { reuseKey: true });
  }

  /** Forgets this phone's push key for a core (unpair). */
  async forget(coreId: string): Promise<void> {
    await this.kv.delete(keyName(coreId));
  }

  async payloadKey(coreId: string): Promise<Bytes | null> {
    const k = await this.kv.get(keyName(coreId));
    return k ? b64uDecode(k) : null;
  }

  /**
   * Decrypts a native push `data` map: `{p: JSON "{n,c}"}` (FCM data /
   * APNs custom key) or `{n, c}` directly. `coreId` picks the key.
   */
  async decrypt(coreId: string, data: Record<string, unknown>): Promise<PushPayload> {
    const key = await this.payloadKey(coreId);
    if (!key) throw new Error("no push key for this core");
    return decryptNativePush(key, extractSealed(data));
  }

  /** Raises a local notification for an event of an enabled category received over E2E. */
  async onEvent(coreId: string, event: Event): Promise<LocalNotification | null> {
    const trigger = triggerFor(event);
    if (!trigger) return null;
    const prefs = await this.prefs();
    if (!prefs.categories.includes(trigger.category)) return null;
    const detailed = prefs.lockScreen === "detailed";
    const approval = event.kind === "ApprovalRequested" ? event.payload.approval : null;
    let n: LocalNotification;
    if (approval) {
      // Approve / Reject buttons; approving a dangerous request opens the app for biometrics.
      n = approvalNotification({ coreId, approvalId: approval.id, summary: approval.actionSummary, stepUp: isDangerous(approval), detailed }, this.text);
    } else {
      const body = !detailed // lock-screen privacy
        ? this.text.generic()
        : trigger.detail
          ? `${this.text.category(trigger.category)}: ${trigger.detail}`
          : this.text.category(trigger.category);
      n = { id: trigger.key, title: "Orkestr", body, data: { kind: trigger.category, coreId } };
    }
    await this.notifier.show(n);
    return n;
  }

  /** Subscribes to a connected core's events for local notifications. */
  attach(client: RemoteClient, coreId: string): () => void {
    return client.subscribe(["*"], (ev) => {
      void this.onEvent(coreId, ev).catch(() => undefined);
    });
  }
}

export function extractSealed(data: Record<string, unknown>): { n: string; c: string } {
  let src: unknown = data;
  if (typeof data.p === "string") {
    try {
      src = JSON.parse(data.p);
    } catch {
      throw new Error("malformed push payload");
    }
  }
  const s = src as { n?: unknown; c?: unknown };
  if (typeof s.n !== "string" || typeof s.c !== "string") throw new Error("malformed push payload");
  return { n: s.n, c: s.c };
}

/**
 * Maps notification data (local or decrypted push) to a screen. `actionId`
 * "approve" (the button that opens the app for a step-up approval) starts
 * the biometric approval on the detail screen.
 */
export function routeForNotification(data: Record<string, unknown> | undefined, fallbackCoreId?: string, actionId?: string): NotificationRoute {
  const coreId = typeof data?.coreId === "string" ? data.coreId : fallbackCoreId;
  const kind = data?.kind ?? data?.category ?? data?.k;
  if ((kind === "approval" || typeof data?.approvalId === "string") && coreId) {
    if (typeof data?.approvalId !== "string") return { screen: "Approvals", coreId };
    return actionId === "approve"
      ? { screen: "ApprovalDetail", coreId, approvalId: data.approvalId, autoApprove: true }
      : { screen: "ApprovalDetail", coreId, approvalId: data.approvalId };
  }
  return coreId ? { screen: "Home", coreId } : { screen: "Home" };
}
