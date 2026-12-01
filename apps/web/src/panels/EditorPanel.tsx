import { Button, EmptyState, Input } from "@orkestr/ui";
import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { type RemoteClient, errorCode } from "../remote";

/** The file open in the editor: saving always targets it, not the current inputs. */
interface OpenFile {
  projectId: string;
  path: string;
  hash: string;
  readonly: boolean;
  /** Content as last read from / written to the core. */
  saved: string;
}

/** Minimal text editor over `files.read` / `files.write` (optimistic concurrency via hash). */
export function EditorPanel({ client, projectId }: { client: RemoteClient; projectId: string | null }) {
  const { t } = useTranslation();
  const [path, setPath] = useState("");
  const [file, setFile] = useState<OpenFile | null>(null);
  const [content, setContent] = useState("");
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Path waiting for "discard unsaved changes?" before it replaces the open file. */
  const [pending, setPending] = useState<{ projectId: string; path: string } | null>(null);
  const dirty = file !== null && !file.readonly && content !== file.saved;

  // Closing or reloading the page with unsaved text asks the browser to confirm.
  useEffect(() => {
    if (!dirty) return;
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, [dirty]);

  if (!projectId) return <EmptyState title={t("editor.pickProject")} />;

  const load = async (target: { projectId: string; path: string }) => {
    setPending(null);
    setBusy(true);
    setStatus(null);
    try {
      const r = await client.call("files.read", target);
      if (r.binary || r.content === null) {
        setStatus(t("editor.binary"));
      } else {
        setFile({ projectId: target.projectId, path: r.path, hash: r.hash, readonly: r.readonly, saved: r.content });
        setContent(r.content);
      }
    } catch (err) {
      setStatus(t(`errors.${errorCode(err)}`, { defaultValue: t("errors.internal") }));
    } finally {
      setBusy(false);
    }
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const target = { projectId, path: path.trim() };
    // Opening another file over unsaved edits needs an explicit "discard".
    if (dirty) setPending(target);
    else void load(target);
  };

  const save = async () => {
    if (!file) return;
    setBusy(true);
    const text = content;
    try {
      const r = await client.call("files.write", { projectId: file.projectId, path: file.path, content: text, expectedHash: file.hash });
      setFile({ ...file, hash: r.hash, saved: text });
      setStatus(t("editor.saved"));
    } catch (err) {
      setStatus(t(`errors.${errorCode(err)}`, { defaultValue: t("errors.internal") }));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label={t("tabs.editor")} className="web-stack">
      <form className="web-toolbar" onSubmit={submit}>
        <Input aria-label={t("editor.path")} placeholder={t("editor.path")} value={path} onChange={(e) => setPath(e.target.value)} />
        <Button type="submit" disabled={busy || !path.trim()}>
          {t("editor.open")}
        </Button>
      </form>
      {pending && (
        <div role="alert" className="web-toolbar">
          <span>{t("editor.discardConfirm", { path: file?.path ?? "" })}</span>
          <Button size="sm" variant="danger" onClick={() => void load(pending)}>
            {t("editor.discard")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setPending(null)}>
            {t("common.cancel")}
          </Button>
        </div>
      )}
      {file && (
        <>
          <p className="web-muted">
            {file.path}
            {dirty ? ` · ${t("editor.unsaved")}` : ""}
          </p>
          <textarea
            aria-label={t("editor.content")}
            className="web-editor"
            spellCheck={false}
            readOnly={file.readonly}
            value={content}
            onChange={(e) => setContent(e.target.value)}
          />
          <Button variant="primary" loading={busy} disabled={file.readonly || !dirty} onClick={() => void save()}>
            {t("editor.save")}
          </Button>
        </>
      )}
      {status && <p role="status">{status}</p>}
    </section>
  );
}
