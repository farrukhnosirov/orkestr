import "./src/i18n";

import * as Notifications from "expo-notifications";
import { StatusBar } from "expo-status-bar";
import { useEffect, useMemo, useRef, useState } from "react";
import { ActivityIndicator, AppState, View } from "react-native";
import { SafeAreaProvider } from "react-native-safe-area-context";

import { configureNotificationCategories, configureNotificationChannel } from "./src/adapters/expo";
import { notificationText, sharedAppDeps } from "./src/appDeps";
import { APPROVAL_STEPUP_CATEGORY, APPROVE_ACTION, handleNotificationAction } from "./src/core";
import i18n, { loadLanguage } from "./src/i18n";
import { RootNavigator, navigationRef } from "./src/navigation/RootNavigator";
import { type Navigator, type RootStackParamList, handleNotificationTap } from "./src/navigation/types";
import { type Deps, DepsProvider } from "./src/state/deps";
import { colors } from "./src/ui/theme";

export default function App({ deps: injected }: { deps?: Deps }) {
  const deps = useMemo(() => injected ?? sharedAppDeps(), [injected]);
  const [initial, setInitial] = useState<keyof RootStackParamList | null>(null);
  const pendingTap = useRef<{ data: Record<string, unknown>; actionId?: string } | null>(null);

  useEffect(() => {
    configureNotificationChannel();
    const categories = () =>
      void configureNotificationCategories({
        approve: i18n.t("notifications.approve"),
        approveInApp: i18n.t("notifications.approveInApp"),
        reject: i18n.t("notifications.reject"),
      }).catch(() => undefined);
    categories();
    i18n.on("languageChanged", categories);
    let alive = true;
    const signedIn = () => deps.core.session?.authenticated === true;
    const route = (data: Record<string, unknown>, actionId?: string) => {
      if (navigationRef.isReady()) handleNotificationTap(navigationRef as unknown as Navigator, data, actionId);
      else pendingTap.current = { data, ...(actionId ? { actionId } : {}) };
    };
    const sub = Notifications.addNotificationResponseReceivedListener((r) => {
      const data = (r.notification.request.content.data as Record<string, unknown> | undefined) ?? {};
      const action = r.actionIdentifier;
      if (action !== Notifications.DEFAULT_ACTION_IDENTIFIER) {
        // Approve on a step-up approval opened the app: confirm with biometrics on the detail screen.
        if (action === APPROVE_ACTION && (data.stepUp === "1" || r.notification.request.content.categoryIdentifier === APPROVAL_STEPUP_CATEGORY)) {
          if (signedIn()) route(data, APPROVE_ACTION);
          return;
        }
        // Background buttons: the background task handles them unless the app is in front.
        if (AppState.currentState === "active") {
          void handleNotificationAction(deps.core, { actionId: action, notificationId: r.notification.request.identifier, data }, notificationText);
        }
        return;
      }
      if (!signedIn()) return; // signed out: the tap lands on sign-in
      route(data);
    });
    void (async () => {
      await loadLanguage(deps.core.o.kv, Intl.DateTimeFormat().resolvedOptions().locale).catch(() => undefined);
      await deps.core.restore().catch(() => null);
      // A stored sign-in may have expired on the gateway (offline: keep it, screens show the error).
      if ((await deps.core.sessionValid()) === false && signedIn()) await deps.core.expireSession().catch(() => undefined);
      // The tap that launched the app is read before the navigator mounts, so `onReady` routes it.
      const last = await Notifications.getLastNotificationResponseAsync().catch(() => null);
      if (!alive) return;
      if (last && !pendingTap.current) {
        const data = (last.notification.request.content.data as Record<string, unknown> | undefined) ?? {};
        const action = last.actionIdentifier;
        if (action === Notifications.DEFAULT_ACTION_IDENTIFIER) pendingTap.current = { data };
        else if (action === APPROVE_ACTION && data.stepUp === "1") pendingTap.current = { data, actionId: APPROVE_ACTION };
      }
      setInitial(signedIn() ? "Cores" : "Login");
    })();
    return () => {
      alive = false;
      sub.remove();
      i18n.off("languageChanged", categories);
    };
  }, [deps]);

  return (
    <SafeAreaProvider>
      <DepsProvider deps={deps}>
        <StatusBar style="light" />
        {initial ? (
          <RootNavigator
            initial={initial}
            onReady={() => {
              if (pendingTap.current && initial !== "Login") {
                handleNotificationTap(navigationRef as unknown as Navigator, pendingTap.current.data, pendingTap.current.actionId);
                pendingTap.current = null;
              }
            }}
          />
        ) : (
          <View style={{ flex: 1, backgroundColor: colors.bg, alignItems: "center", justifyContent: "center" }} testID="app-root">
            <ActivityIndicator color={colors.accent} />
          </View>
        )}
      </DepsProvider>
    </SafeAreaProvider>
  );
}
