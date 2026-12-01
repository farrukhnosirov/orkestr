import { useState } from "react";
import { useTranslation } from "react-i18next";
import { View } from "react-native";

import { errorText } from "../i18n/errorText";
import { useDeps, errorCode } from "../state/deps";
import type { ScreenProps } from "../navigation/types";
import { Button, Card, ErrorText, Field, H1, Muted, Screen } from "../ui/components";

/** The Android emulator's address of the host machine: a development convenience only. */
const DEV_GATEWAY_URL = "http://10.0.2.2:8787";

export default function LoginScreen({ navigation, route }: ScreenProps<"Login">) {
  const { t } = useTranslation();
  const { core } = useDeps();
  // Release builds start empty: the user enters their own (https) gateway.
  const [url, setUrl] = useState(core.session?.url ?? (__DEV__ ? DEV_GATEWAY_URL : ""));
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await core.login(url, code);
      // A pairing link opened before signing in continues after it.
      const offer = route.params?.offer;
      navigation.reset(
        offer ? { index: 1, routes: [{ name: "Cores" }, { name: "Pairing", params: { offer } }] } : { index: 0, routes: [{ name: "Cores" }] },
      );
    } catch (e) {
      setError(errorCode(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Screen testID="screen-login" top>
      <H1>{t("login.title")}</H1>
      <Muted>{t("login.subtitle")}</Muted>
      <View style={{ height: 16 }} />
      <Card>
        <Field
          label={t("login.gatewayUrl")}
          value={url}
          onChangeText={setUrl}
          keyboardType="url"
          autoCapitalize="none"
          autoCorrect={false}
          placeholder="https://gateway.example.com"
          testID="login-gateway-url"
        />
        <Field
          label={t("login.totp")}
          value={code}
          onChangeText={setCode}
          keyboardType="number-pad"
          maxLength={8}
          placeholder="123456"
          testID="login-totp"
        />
        <ErrorText testID="login-error">{error ? errorText(t, error) : null}</ErrorText>
        <Button label={t("login.signIn")} onPress={submit} busy={busy} disabled={!url.trim() || code.trim().length < 6} testID="login-submit" />
      </Card>
      <Card>
        <Button label={t("login.passkey")} onPress={() => undefined} disabled variant="secondary" testID="login-passkey" />
        <View style={{ height: 8 }} />
        <Muted testID="login-passkey-note">{t("login.passkeyUnimplemented")}</Muted>
      </Card>
    </Screen>
  );
}
