/** Production dependencies: MobileCore over the Expo adapters. */
import * as Device from "expo-device";
import { Platform } from "react-native";

import { ExpoBiometricGate, ExpoNotifier, ExpoSecureKV, ExpoSpeaker, nativePushConfigured } from "./adapters/expo";
import { nativePlatformKeys, nativeSpeechInput } from "./adapters/native";
import { useExpoRecorder } from "./adapters/recorder";
import { MobileCore, type NotificationText } from "./core";
import i18n from "./i18n";
import type { Deps } from "./state/deps";

/** Notification wording in the interface language (also used by the background task). */
export const notificationText: NotificationText = {
  generic: () => i18n.t("notifications.generic"),
  category: (c) => i18n.t(`settings.category.${c}`),
  resolved: (d) => i18n.t(d === "Approve" ? "notifications.approved" : "notifications.rejected"),
  needsApp: () => i18n.t("notifications.needsApp"),
};

export function createAppDeps(): Deps {
  const core = new MobileCore({
    kv: new ExpoSecureKV(),
    gate: new ExpoBiometricGate(),
    notifier: new ExpoNotifier(),
    platform: Platform.OS,
    deviceName: Device.deviceName ?? Device.modelName ?? `Orkestr ${Platform.OS}`,
    keyStorage: Platform.OS === "ios" ? "ios-keychain-wrapped" : "android-keystore-wrapped",
    stepUpPrompt: "Orkestr",
    notificationText,
    // Android: step-up and device keys generated inside Keystore (StrongBox / TEE).
    platformKeys: nativePlatformKeys({ subtitle: () => i18n.t("approvals.stepUpNote"), cancel: () => i18n.t("common.cancel") }),
  });
  return {
    core,
    speaker: new ExpoSpeaker(),
    useRecorder: useExpoRecorder,
    speech: nativeSpeechInput(),
    pushConfigured: nativePushConfigured(),
    platform: Platform.OS,
  };
}

let shared: Deps | null = null;

/** One app instance per JS runtime: the UI and the background notification task share it. */
export function sharedAppDeps(): Deps {
  shared ??= createAppDeps();
  return shared;
}
