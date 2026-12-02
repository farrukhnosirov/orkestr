import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { View } from "react-native";

import { errorText } from "../i18n/errorText";
import { PUSH_CATEGORIES, type PushPrefs, onDeviceSpeechEnabled, registerStepUpAfterPairing, setOnDeviceSpeech } from "../core";
import { setLanguage } from "../i18n";
import type { ScreenProps } from "../navigation/types";
import { errorCode, useClient, useDeps } from "../state/deps";
import { Body, Button, Card, ConfirmDialog, ErrorText, H1, Muted, Screen, Toggle } from "../ui/components";

export default function SettingsScreen({ navigation, route }: ScreenProps<"Settings">) {
  const { t, i18n } = useTranslation();
  const { core, pushConfigured, speech } = useDeps();
  const coreId = route.params?.coreId;
  const { client } = useClient(coreId);
  const [prefs, setPrefs] = useState<PushPrefs | null>(null);
  const [pushStatus, setPushStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmUnpair, setConfirmUnpair] = useState(false);
  const [hasStepUp, setHasStepUp] = useState<boolean | null>(null);
  const [isAdmin, setIsAdmin] = useState(false);
  const [unpairing, setUnpairing] = useState(false);
  const [unpairNote, setUnpairNote] = useState<string | null>(null);
  const [keyLevel, setKeyLevel] = useState<string | null>(null);
  const [canUpgrade, setCanUpgrade] = useState(false);
  const [deviceSpeech, setDeviceSpeech] = useState<{ on: boolean; available: boolean } | null>(null);

  const loadKey = () => {
    if (!coreId) return;
    void core.stepUpKeys.meta(coreId).then((m) => {
      setHasStepUp(m !== null);
      setKeyLevel(m?.storage === "native" ? (m.securityLevel ?? "unknown") : null);
    });
    void core.stepUpKeys.canUpgrade(coreId).then(setCanUpgrade);
  };

  useEffect(() => {
    void core.push.prefs().then(setPrefs);
    loadKey();
    if (speech) void Promise.all([onDeviceSpeechEnabled(core.o.kv), speech.availability()]).then(([on, a]) => setDeviceSpeech({ on, available: a.available }));
    if (coreId) void core.store.get(coreId).then((r) => setIsAdmin(r?.role === "admin"));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [core, coreId]);

  /** Saves the choice and sends it to the computers that push to this phone. */
  const update = async (p: PushPrefs) => {
    setPrefs(p);
    setPushStatus(null);
    try {
      const failed = await core.updatePushPrefs(p);
      if (failed.length > 0) setPushStatus(t("settings.pushSyncFailed"));
    } catch (e) {
      setError(errorCode(e));
    }
  };

  const registerPush = async () => {
    if (!client || !coreId) return;
    setError(null);
    try {
      const r = await core.push.registerNative(client, coreId);
      setPushStatus(r.status === "registered" ? t(r.deliverable ? "settings.pushRegistered" : "settings.pushNotDeliverable") : t(r.reason === "permission" ? "settings.pushPermission" : "settings.pushUnavailable"));
    } catch (e) {
      setError(errorCode(e));
    }
  };

  const setupStepUp = async () => {
    if (!client || !coreId) return;
    const rec = await core.store.get(coreId);
    if (!rec) return;
    const r = await registerStepUpAfterPairing(client, rec, core.stepUpKeys);
    setHasStepUp(r.registered);
    if (!r.registered) setError(r.error ?? "internal");
    loadKey();
  };

  const upgradeKey = async () => {
    if (!client || !coreId) return;
    setError(null);
    if (!(await core.upgradeStepUp(coreId, client))) setError("internal");
    loadKey();
  };

  return (
    <Screen testID="screen-settings">
      <H1>{t("settings.title")}</H1>
      <ErrorText testID="settings-error">{error ? errorText(t, error) : null}</ErrorText>

      <Card title={t("settings.language")}>
        <View style={{ flexDirection: "row", gap: 8 }}>
          {(["en", "ru"] as const).map((l) => (
            <View key={l} style={{ flex: 1 }}>
              <Button label={t(`settings.lang.${l}`)} variant={i18n.language === l ? "primary" : "secondary"} onPress={() => void setLanguage(l, core.o.kv)} testID={`settings-lang-${l}`} />
            </View>
          ))}
        </View>
      </Card>

      <Card title={t("settings.notifications")}>
        {!pushConfigured ? <Muted testID="settings-push-unavailable">{t("settings.pushUnavailable")}</Muted> : null}
        {prefs
          ? PUSH_CATEGORIES.map((c) => (
              <Toggle
                key={c}
                label={t(`settings.category.${c}`)}
                value={prefs.categories.includes(c)}
                onChange={(on) => void update({ ...prefs, categories: on ? [...prefs.categories, c] : prefs.categories.filter((x) => x !== c) })}
                testID={`settings-cat-${c}`}
              />
            ))
          : null}
        {prefs ? (
          <Toggle
            label={t("settings.lockScreenDetails")}
            hint={t("settings.lockScreenHint")}
            value={prefs.lockScreen === "detailed"}
            onChange={(on) => void update({ ...prefs, lockScreen: on ? "detailed" : "generic" })}
            testID="settings-lockscreen"
          />
        ) : null}
        {coreId ? <Button label={t("settings.registerPush")} variant="secondary" onPress={() => void registerPush()} disabled={!client} testID="settings-register-push" /> : null}
        {pushStatus ? <Body testID="settings-push-status">{pushStatus}</Body> : null}
      </Card>

      {deviceSpeech ? (
        <Card title={t("settings.voice")}>
          <Toggle
            label={t("settings.onDeviceSpeech")}
            hint={deviceSpeech.available ? t("settings.onDeviceSpeechHint") : t("settings.onDeviceSpeechUnavailable")}
            value={deviceSpeech.on}
            onChange={(on) => {
              setDeviceSpeech({ ...deviceSpeech, on });
              void setOnDeviceSpeech(core.o.kv, on);
            }}
            testID="settings-device-speech"
          />
        </Card>
      ) : null}

      {coreId ? (
        <Card title={t("settings.security")}>
          <Body>{hasStepUp ? t("settings.stepUpOn") : t("pairing.stepUpMissing")}</Body>
          {hasStepUp ? (
            <Muted testID="settings-key-storage">
              {keyLevel === "software"
                ? t("settings.keyKeystoreSoftware")
                : keyLevel
                  ? t("settings.keyHardware", { level: t(`settings.keyLevel.${keyLevel}`, { defaultValue: keyLevel }) })
                  : t("settings.keySoftware")}
            </Muted>
          ) : null}
          {hasStepUp && canUpgrade ? <Button label={t("settings.upgradeKey")} variant="secondary" onPress={() => void upgradeKey()} disabled={!client} testID="settings-upgrade-key" /> : null}
          {hasStepUp === false ? <Button label={t("settings.setupStepUp")} onPress={() => void setupStepUp()} disabled={!client} testID="settings-setup-stepup" /> : null}
          <View style={{ height: 8 }} />
          <Button label={t("settings.unpair")} variant="danger" onPress={() => setConfirmUnpair(true)} busy={unpairing} testID="settings-unpair" />
        </Card>
      ) : null}

      <Button
        label={t("settings.logout")}
        variant="ghost"
        onPress={() =>
          void core.logout().then(() => navigation.reset({ index: 0, routes: [{ name: "Login" }] }))
        }
        testID="settings-logout"
      />

      <ConfirmDialog
        visible={confirmUnpair}
        testID="unpair-confirm"
        danger
        title={t("settings.unpair")}
        message={t(isAdmin ? "settings.unpairConfirmAdmin" : "settings.unpairConfirm")}
        confirmLabel={t("settings.unpair")}
        cancelLabel={t("common.cancel")}
        onCancel={() => setConfirmUnpair(false)}
        onConfirm={() => {
          setConfirmUnpair(false);
          if (!coreId) return;
          setUnpairing(true);
          void core
            .unpair(coreId, { revoke: true })
            .then((r) => {
              setUnpairing(false);
              if (r.revoked) navigation.reset({ index: 0, routes: [{ name: "Cores" }] });
              else setUnpairNote(r.reason === "not_admin" ? t("settings.unpairNotAdmin") : t("settings.unpairRevokeFailed", { error: r.error ?? "" }));
            })
            .catch(() => setUnpairing(false));
        }}
      />
      <ConfirmDialog
        visible={unpairNote !== null}
        testID="unpair-note"
        title={t("settings.unpairedTitle")}
        message={unpairNote ?? ""}
        confirmLabel={t("common.confirm")}
        cancelLabel={t("common.back")}
        onCancel={() => navigation.reset({ index: 0, routes: [{ name: "Cores" }] })}
        onConfirm={() => navigation.reset({ index: 0, routes: [{ name: "Cores" }] })}
      />
    </Screen>
  );
}
