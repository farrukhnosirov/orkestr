import { useState } from "react";
import { useTranslation } from "react-i18next";
import { TextInput, View } from "react-native";

import { errorText } from "../i18n/errorText";
import { readFile, saveFile } from "../core";
import type { ScreenProps } from "../navigation/types";
import { errorCode, useClient } from "../state/deps";
import { Body, Button, Card, ConfirmDialog, ErrorText, Field, Muted, Screen, s } from "../ui/components";
import { ProjectPicker } from "./ProjectPicker";

/** The file that is open: save and reload always target it, never the current inputs. */
interface OpenFile {
  projectId: string;
  path: string;
  hash: string;
  readonly: boolean;
}

/** Light editing: `files.read` → textarea → `files.write` with the hash guard. */
export default function EditorScreen({ route }: ScreenProps<"Editor">) {
  const { t } = useTranslation();
  const { coreId } = route.params;
  const { client, error: connError } = useClient(coreId);
  const [projectId, setProjectId] = useState<string | null>(route.params.projectId ?? null);
  const [path, setPath] = useState(route.params.path ?? "");
  const [file, setFile] = useState<OpenFile | null>(null);
  const [content, setContent] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Another file waiting for "discard unsaved changes?". */
  const [pending, setPending] = useState<{ projectId: string; path: string } | null>(null);

  const load = async (target: { projectId: string; path: string }) => {
    if (!client) return;
    setPending(null);
    setBusy(true);
    setError(null);
    setStatus(null);
    try {
      const f = await readFile(client, target.projectId, target.path);
      if (f.binary || f.content === null) {
        // The open file (and its unsaved text) stays as it was.
        setError("binary_file");
      } else {
        setFile({ projectId: target.projectId, path: f.path, hash: f.hash, readonly: f.readonly });
        setContent(f.content);
        setDirty(false);
        if (f.readonly) setStatus(t("editor.readonly"));
      }
    } catch (e) {
      setError(errorCode(e));
    } finally {
      setBusy(false);
    }
  };

  const open = () => {
    if (!projectId || !path.trim()) return;
    const target = { projectId, path: path.trim() };
    if (dirty) setPending(target);
    else void load(target);
  };

  const save = async () => {
    if (!client || !file || content === null) return;
    setBusy(true);
    setError(null);
    const text = content;
    try {
      const r = await saveFile(client, file.projectId, file.path, text, file.hash);
      if (r.status === "saved") {
        setFile({ ...file, hash: r.hash });
        setDirty(false);
        setStatus(t("editor.saved"));
      } else {
        setError("conflict");
      }
    } catch (e) {
      setError(errorCode(e));
    } finally {
      setBusy(false);
    }
  };

  const e = connError ?? error;
  return (
    <Screen testID="screen-editor">
      <ProjectPicker client={client} value={projectId} onChange={setProjectId} />
      <Field label={t("editor.path")} value={path} onChangeText={setPath} placeholder="src/main.rs" testID="editor-path" />
      <Button label={t("editor.open")} onPress={open} busy={busy && content === null} disabled={!client || !projectId || !path.trim()} variant="secondary" testID="editor-open" />
      <ErrorText testID="editor-error">{e ? errorText(t, e) : null}</ErrorText>
      {e === "conflict" && file ? <Button label={t("editor.reload")} onPress={() => void load(file)} variant="ghost" testID="editor-reload" /> : null}
      {status ? <Body testID="editor-status">{status}</Body> : null}
      {content !== null && file ? (
        <Card title={file.path}>
          <TextInput
            testID="editor-content"
            value={content}
            onChangeText={(v) => {
              setContent(v);
              setDirty(true);
            }}
            editable={!file.readonly}
            multiline
            autoCapitalize="none"
            autoCorrect={false}
            textAlignVertical="top"
            style={[s.input, s.mono, { minHeight: 320 }]}
          />
          <View style={{ height: 12 }} />
          <Button label={t("editor.save")} onPress={() => void save()} busy={busy} disabled={!dirty || file.readonly} testID="editor-save" />
          <Muted>{t("editor.hashGuard")}</Muted>
        </Card>
      ) : null}
      <ConfirmDialog
        visible={pending !== null}
        testID="editor-discard"
        danger
        title={t("editor.discardTitle")}
        message={t("editor.discardConfirm", { path: file?.path ?? "" })}
        confirmLabel={t("editor.discard")}
        cancelLabel={t("common.cancel")}
        onCancel={() => setPending(null)}
        onConfirm={() => pending && void load(pending)}
      />
    </Screen>
  );
}
