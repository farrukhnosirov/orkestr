/**
 * External modules and the emergency stop: "Stop All AI" stops every module
 * backend and nothing restarts it by itself. The main window says which
 * modules it stopped (a notification with "Start") and, once the emergency
 * stop is lifted (`emergency.reset`), offers to start them again.
 */
import { t } from "../i18n";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { useSecurityStore } from "../features/security/store";
import { restartExternalModule } from "./actions";
import { stoppedByEmergency } from "./external";
import { moduleName } from "./names";
import { type ModulesState, useModulesStore } from "./store";

type Snapshot = Pick<ModulesState, "status" | "modules" | "installed">;

/** External modules whose backend the emergency stop stopped (enabled, waiting for the user). */
export function emergencyStoppedModules(
  s: Snapshot = useModulesStore.getState(),
): string[] {
  if (s.status !== "ready") return [];
  return s.modules.filter((m) => stoppedByEmergency(m, s)).map((m) => m.id);
}

/** Starts the given modules' backends again (each reports its own outcome). */
export async function startModulesAgain(ids: readonly string[]): Promise<void> {
  for (const id of ids) {
    if (
      stoppedByEmergency(
        useModulesStore.getState().modules.find((m) => m.id === id),
      )
    ) {
      await restartExternalModule(id);
    }
  }
}

const names = (ids: readonly string[]) =>
  ids
    .map((id) =>
      moduleName(
        id,
        useModulesStore.getState().modules.find((m) => m.id === id),
      ),
    )
    .join(", ");

function notifyStopped(ids: readonly string[]): void {
  useNotificationsStore
    .getState()
    .notify(
      "Warning",
      t("modules:toast.emergencyStopped", { list: names(ids) }),
      t("modules:toast.emergencyStoppedBody"),
      {
        label: t("modules:toast.startAgain"),
        run: () => startModulesAgain(ids),
      },
    );
}

function notifyLifted(ids: readonly string[]): void {
  useNotificationsStore
    .getState()
    .notify(
      "Info",
      t("modules:toast.emergencyLifted"),
      t("modules:toast.emergencyLiftedBody", { list: names(ids) }),
      {
        label: t("modules:toast.startAgain"),
        run: () => startModulesAgain(ids),
      },
    );
}

/**
 * Follows the module and emergency state (main window only); returns the
 * disposer. Modules newly stopped by the emergency stop → a warning with
 * "Start"; the emergency stop lifted while some still wait → an offer to
 * start them again.
 */
export function watchEmergencyStoppedModules(): () => void {
  let known = new Set(emergencyStoppedModules());
  const offModules = useModulesStore.subscribe((s) => {
    const now = emergencyStoppedModules(s);
    const fresh = now.filter((id) => !known.has(id));
    known = new Set(now);
    if (fresh.length > 0) notifyStopped(fresh);
  });
  const offSecurity = useSecurityStore.subscribe((s, prev) => {
    if (!prev.flags.allStopped || s.flags.allStopped) return;
    const waiting = emergencyStoppedModules();
    if (waiting.length > 0) notifyLifted(waiting);
  });
  return () => {
    offModules();
    offSecurity();
  };
}
