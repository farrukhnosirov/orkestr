import type { Intent } from "@orkestr/client";
import type { TFunction } from "i18next";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Text, View } from "react-native";

import { errorText } from "../i18n/errorText";
import { type ConfirmDetail, type VoiceMessage, VoiceInput, executeTranscript, loadIntentContext } from "../core";
import type { ScreenProps } from "../navigation/types";
import { errorCode, useAsync, useClient, useDeps } from "../state/deps";
import { Button, Card, ConfirmDialog, ErrorText, Field, Muted, Screen } from "../ui/components";
import { colors } from "../ui/theme";
import { ProjectPicker } from "./ProjectPicker";

/** A voice reply in the interface language (enum values translated too). */
export function voiceText(t: TFunction, m: VoiceMessage): string {
  switch (m.key) {
    case "approvalResolved":
      return t("voice.approvalResolved", { ...m.values, status: t(`approvals.status.${m.values.status}`, { defaultValue: m.values.status }) });
    case "agentStatus": {
      const state = t(`agentState.${m.values.state}`, { defaultValue: m.values.state });
      return m.values.activity
        ? t("voice.agentStatusActivity", { agent: m.values.agent, state, activity: m.values.activity })
        : t("voice.agentStatus", { agent: m.values.agent, state });
    }
    default:
      return t(`voice.${m.key}`, m.values);
  }
}

/** What the voice confirmation asks; approve/reject name the exact request. */
function confirmText(t: TFunction, intent: Intent, detail: ConfirmDetail): string {
  const a = detail.approval;
  if ((intent.kind === "approve" || intent.kind === "reject") && a) {
    return t(`manager.intent.${intent.kind}This`, { summary: a.actionSummary, risk: t(`risk.${a.risk}`, { defaultValue: a.risk }) });
  }
  return t(`manager.intent.${intent.kind}`, { defaultValue: intent.kind });
}

export default function ManagerScreen({ route }: ScreenProps<"Manager">) {
  const { t, i18n } = useTranslation();
  const { core, speaker, useRecorder, speech } = useDeps();
  const recorder = useRecorder();
  // On-device speech recognition when enabled in Settings, else recorder + voice.transcribe.
  const voice = useMemo(() => new VoiceInput({ kv: core.o.kv, speech, recorder }), [core, speech, recorder]);
  const [listening, setListening] = useState<"device" | "core" | null>(null);
  const { coreId } = route.params;
  const { client, error: connError } = useClient(coreId);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [recording, setRecording] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [voiceReply, setVoiceReply] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ intent: Intent; detail: ConfirmDetail; resolve: (ok: boolean) => void } | null>(null);
  const history = useAsync(client && projectId ? async () => (await client.call("manager.history", { projectId, limit: 50 })).messages : null, [client, projectId]);
  const reloadRef = useRef(history.reload);
  reloadRef.current = history.reload;

  useEffect(() => {
    if (!client || !projectId) return;
    return client.subscribe([`project:${projectId}`], (ev) => {
      if (ev.kind === "ManagerMessageAdded") reloadRef.current();
    });
  }, [client, projectId]);

  const send = async () => {
    if (!client || !projectId || !text.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await client.call("manager.chat", { projectId, text: text.trim() });
      setText("");
      history.reload();
    } catch (e) {
      setError(errorCode(e));
    } finally {
      setBusy(false);
    }
  };

  const reply = (s: string) => {
    setVoiceReply(s);
    if (s) speaker.speak(s, i18n.language);
  };

  /** Voice pipeline: record → voice.transcribe → shared intent parser → RPC. */
  const toggleMic = async () => {
    if (!client) return;
    setError(null);
    if (!recording) {
      try {
        setListening(await voice.start(i18n.language));
        setRecording(true);
      } catch (e) {
        setError(errorCode(e) === "permission" ? "mic_permission" : errorCode(e));
      }
      return;
    }
    setRecording(false);
    setListening(null);
    setBusy(true);
    try {
      const { text: said } = await voice.stop(client, i18n.language);
      setText(said);
      if (!said) return;
      const ctx = await loadIntentContext(client, projectId);
      const out = await executeTranscript(client, said, ctx, {
        confirm: (intent, detail) => new Promise((resolve) => setConfirm({ intent, detail, resolve })),
        stepUp: core.stepUp(coreId),
      });
      if (out.status === "ok") {
        if (out.intent.kind === "askManager") {
          setText("");
          history.reload();
        } else reply(out.message ? voiceText(t, out.message) : out.reply);
      } else if (out.status === "failed") setError(out.error);
      else if (out.status === "unsupported" || out.status === "navigate") reply(t("manager.voiceUnsupported"));
      else if (out.status === "cancelled") reply(t("common.cancelled"));
    } catch (e) {
      setError(errorCode(e));
    } finally {
      setBusy(false);
    }
  };

  const shownError = connError ?? error ?? history.error;

  return (
    <Screen testID="screen-manager">
      <ProjectPicker client={client} value={projectId} onChange={setProjectId} />
      <ErrorText testID="manager-error">{shownError ? errorText(t, shownError) : null}</ErrorText>
      <Card title={t("manager.title")}>
        {history.data?.length === 0 ? <Muted>{t("manager.empty")}</Muted> : null}
        {history.data?.map((m) => (
          <View key={m.id} style={{ alignSelf: m.role === "User" ? "flex-end" : "flex-start", maxWidth: "88%", marginVertical: 4 }}>
            <Text
              style={{
                color: m.role === "User" ? colors.inverse : colors.text,
                backgroundColor: m.role === "User" ? colors.accent : colors.surface2,
                padding: 10,
                borderRadius: 12,
                overflow: "hidden",
              }}
            >
              {m.text}
            </Text>
          </View>
        ))}
      </Card>
      {voiceReply ? (
        <Card>
          <Text style={{ color: colors.violet }} testID="manager-voice-reply">
            {voiceReply}
          </Text>
        </Card>
      ) : null}
      <Field label={t("manager.input")} value={text} onChangeText={setText} multiline testID="manager-input" placeholder={t("manager.placeholder")} />
      <View style={{ flexDirection: "row", gap: 8 }}>
        <View style={{ flex: 1 }}>
          <Button label={t("manager.send")} onPress={() => void send()} busy={busy && !recording} disabled={!text.trim() || !projectId} testID="manager-send" />
        </View>
        <View style={{ flex: 1 }}>
          <Button
            label={recording ? t("manager.stopRecording") : t("manager.mic")}
            variant={recording ? "danger" : "secondary"}
            onPress={() => void toggleMic()}
            disabled={!client || (busy && !recording)}
            testID="manager-mic"
          />
        </View>
      </View>
      {listening === "device" ? <Muted testID="manager-listening">{t("manager.listening")}</Muted> : null}
      <Muted>{t("manager.typeInstead")}</Muted>
      <ConfirmDialog
        visible={confirm !== null}
        testID="voice-confirm"
        danger
        title={t("manager.confirmTitle")}
        message={confirm ? confirmText(t, confirm.intent, confirm.detail) : ""}
        confirmLabel={t("common.confirm")}
        cancelLabel={t("common.cancel")}
        onConfirm={() => {
          confirm?.resolve(true);
          setConfirm(null);
        }}
        onCancel={() => {
          confirm?.resolve(false);
          setConfirm(null);
        }}
      />
    </Screen>
  );
}
