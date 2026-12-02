/**
 * Background notification task (expo-task-manager + expo-notifications):
 * - Approve / Reject pressed on a notification while the app is not in the
 *   foreground (expo-notifications runs the task for custom actions);
 * - a data-only native push (detailed lock screen) to decrypt and show.
 * The task is defined at module scope (imported from index.ts) so a headless
 * JS runtime started for it finds it.
 */
import * as Notifications from "expo-notifications";
import * as TaskManager from "expo-task-manager";

import { sharedAppDeps, notificationText } from "./appDeps";
import { handleBackgroundPush, handleNotificationAction } from "./core";
import { loadLanguage } from "./i18n";

export const BACKGROUND_NOTIFICATION_TASK = "orkestr-background-notification";

/** `content.data` of a serialized notification (an object, or JSON text on some paths). */
export function notificationDataOf(n: unknown): Record<string, unknown> {
  const content = (n as { request?: { content?: { data?: unknown; dataString?: unknown } } } | null)?.request?.content;
  if (content?.data && typeof content.data === "object") return content.data as Record<string, unknown>;
  if (typeof content?.dataString === "string") {
    try {
      return JSON.parse(content.dataString) as Record<string, unknown>;
    } catch {
      return {};
    }
  }
  return {};
}

export async function runBackgroundNotification(payload: Record<string, unknown>): Promise<unknown> {
  const { core } = sharedAppDeps();
  await loadLanguage(core.o.kv).catch(() => undefined);
  if (typeof payload.actionIdentifier === "string") {
    const notification = payload.notification as { request?: { identifier?: string } } | undefined;
    return handleNotificationAction(
      core,
      { actionId: payload.actionIdentifier, notificationId: notification?.request?.identifier ?? "", data: notificationDataOf(notification) },
      notificationText,
    );
  }
  return handleBackgroundPush(core, payload, notificationText);
}

TaskManager.defineTask<Record<string, unknown>>(BACKGROUND_NOTIFICATION_TASK, async ({ data, error }) => {
  if (error || !data) return;
  try {
    await runBackgroundNotification(data);
  } catch {
    /* nothing to report to: the notification stays as it was */
  }
});

export function registerBackgroundNotifications(): void {
  void Notifications.registerTaskAsync(BACKGROUND_NOTIFICATION_TASK).catch(() => undefined);
}
