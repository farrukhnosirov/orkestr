/**
 * "Install a module from a file" (Orkestr 2.0, stage 4): pick a `.orkm`
 * package, see what it is (`modules.inspect`: name, publisher, version,
 * signer fingerprint, a warning for unsigned / untrusted packages, the
 * permissions it asks for in plain words, what it adds to the app) and
 * install exactly that package after an explicit confirmation
 * (`modules.install` with the inspected `acceptedSha256`). A new module is
 * installed disabled; "Enable after installing" turns it on right away.
 */
import "../panels/Marketplace/marketplace.css";
import "./modules.css";

import type { ModulePreview } from "@orkestr/module-sdk";
import { Button } from "@orkestr/ui";
import { AlertTriangle, FileSearch, PackagePlus, ShieldAlert, ShieldCheck, X } from "lucide-react";
import { useId, useState } from "react";

import { Overlay } from "../components/Overlay";
import { PathInput } from "../components/PathInput";
import { useNotificationsStore } from "../features/notifications/notificationsStore";
import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { modulesApi } from "./externalApi";
import { ModuleManifestSummary } from "./ModuleManifestSummary";
import { groupFingerprint } from "./permissions";
import { loadModules, setModuleEnabled } from "./store";

type Step = { kind: "pick" } | { kind: "preview"; path: string; preview: ModulePreview };

export interface InstallModuleDialogProps {
  onClose: () => void;
  /** Called after a successful install with the module id. */
  onInstalled?: (id: string) => void;
}

export function InstallModuleDialog({ onClose, onInstalled }: InstallModuleDialogProps) {
  const { t } = useT(["modules", "common"]);
  const titleId = useId();
  const [step, setStep] = useState<Step>({ kind: "pick" });
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const [enableAfter, setEnableAfter] = useState(true);

  const cancel = () => {
    if (!busy) onClose();
  };

  const inspect = async () => {
    const p = path.trim();
    if (!p || busy) return;
    setBusy(true);
    setError(null);
    try {
      const preview = await modulesApi.inspect(p);
      setAcknowledged(false);
      setStep({ kind: "preview", path: p, preview });
    } catch (e) {
      setError(describeError(e));
    } finally {
      setBusy(false);
    }
  };

  const install = async () => {
    if (step.kind !== "preview" || busy) return;
    const { preview } = step;
    const id = preview.manifest.id;
    setBusy(true);
    setError(null);
    try {
      await modulesApi.install(step.path, preview.sha256);
      let enabled = false;
      if (enableAfter) {
        try {
          await setModuleEnabled(id, true, false);
          enabled = true;
        } catch (e) {
          useNotificationsStore.getState().notify("Warning", t("modules:toast.enableFailed", { name: preview.manifest.name }), describeError(e));
        }
      }
      await loadModules();
      useNotificationsStore
        .getState()
        .notify(
          "Success",
          t(preview.installedVersion ? "modules:install.updated" : "modules:install.installed", { name: preview.manifest.name, version: preview.manifest.version }),
          enabled || preview.installedVersion ? undefined : t("modules:install.installedDisabled"),
        );
      onInstalled?.(id);
      onClose();
    } catch (e) {
      setError(describeError(e));
      setBusy(false);
    }
  };

  const preview = step.kind === "preview" ? step.preview : null;
  const unsigned = preview !== null && !preview.signerKeyId;
  const untrusted = preview !== null && !preview.trusted;
  const canInstall = preview !== null && (!untrusted || acknowledged);

  return (
    <Overlay onDismiss={cancel}>
      <div
        className="dialog mp-dialog mod-install"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            cancel();
          }
        }}
      >
        <header className="dialog__header">
          <div className="dialog__icon">
            <PackagePlus size={18} />
          </div>
          <div>
            <h2 id={titleId} className="dialog__title">
              {preview ? t("modules:install.confirmTitle", { name: preview.manifest.name }) : t("modules:install.title")}
            </h2>
            <p className="dialog__subtitle">{preview ? preview.manifest.id : t("modules:install.subtitle")}</p>
          </div>
          <button type="button" className="dialog__close" aria-label={t("common:actions.close")} onClick={cancel}>
            <X size={16} />
          </button>
        </header>

        <div className="dialog__body">
          {step.kind === "pick" && (
            <form
              className="mod-install__pick"
              onSubmit={(e) => {
                e.preventDefault();
                void inspect();
              }}
            >
              <PathInput
                kind="file"
                label={t("modules:install.file")}
                placeholder={t("modules:install.filePlaceholder")}
                dialogTitle={t("modules:install.pick")}
                value={path}
                onPathChange={setPath}
                autoFocus
              />
              <p className="mp-muted">{t("modules:install.pickHint")}</p>
            </form>
          )}

          {preview && (
            <div className="mod-install__preview">
              <dl className="mod-install__facts">
                <dt>{t("modules:install.name")}</dt>
                <dd>{preview.manifest.name}</dd>
                <dt>{t("modules:install.publisher")}</dt>
                <dd>{preview.manifest.publisher}</dd>
                <dt>{t("modules:install.version")}</dt>
                <dd>
                  {preview.installedVersion
                    ? t("modules:install.versionUpdate", { from: preview.installedVersion, to: preview.manifest.version })
                    : preview.manifest.version}
                </dd>
                {preview.manifest.description && (
                  <>
                    <dt>{t("modules:install.description")}</dt>
                    <dd>{preview.manifest.description}</dd>
                  </>
                )}
              </dl>

              {preview.trusted ? (
                <div className="mod-install__trust mod-install__trust--ok" role="status">
                  <ShieldCheck size={16} aria-hidden="true" />
                  <span>{t("modules:install.trusted")}</span>
                </div>
              ) : (
                <div className="mod-install__trust mod-install__trust--warn" role="alert">
                  <ShieldAlert size={16} aria-hidden="true" />
                  <span>{unsigned ? t("modules:install.unsigned") : t("modules:install.untrusted")}</span>
                </div>
              )}
              {preview.signerFingerprint && (
                <div className="mp-fingerprint mp-fingerprint--small" aria-label={t("modules:install.fingerprint")}>
                  <code>{groupFingerprint(preview.signerFingerprint)}</code>
                </div>
              )}
              {preview.signerKeyId && <p className="mp-muted">{t("modules:install.keyId", { keyId: preview.signerKeyId })}</p>}

              <ModuleManifestSummary manifest={preview.manifest} />

              {untrusted && (
                <label className="mod-install__check">
                  <input type="checkbox" checked={acknowledged} onChange={(e) => setAcknowledged(e.target.checked)} />
                  <span>{t("modules:install.acknowledge")}</span>
                </label>
              )}
              {!preview.installedVersion && (
                <label className="mod-install__check">
                  <input type="checkbox" checked={enableAfter} onChange={(e) => setEnableAfter(e.target.checked)} />
                  <span>{t("modules:install.enableAfter")}</span>
                </label>
              )}
            </div>
          )}

          {error && (
            <p className="mp-error mod-install__error" role="alert">
              <AlertTriangle size={14} aria-hidden="true" /> {error}
            </p>
          )}
        </div>

        <footer className="dialog__footer">
          {preview && (
            <Button
              variant="ghost"
              disabled={busy}
              onClick={() => {
                setStep({ kind: "pick" });
                setError(null);
              }}
            >
              {t("modules:install.back")}
            </Button>
          )}
          <Button variant="ghost" disabled={busy} onClick={cancel}>
            {t("common:actions.cancel")}
          </Button>
          {preview ? (
            <Button variant={untrusted ? "danger" : "primary"} loading={busy} disabled={!canInstall} onClick={() => void install()}>
              {preview.installedVersion ? t("modules:install.update") : t("modules:install.install")}
            </Button>
          ) : (
            <Button variant="primary" leftIcon={<FileSearch size={14} />} loading={busy} disabled={!path.trim()} onClick={() => void inspect()}>
              {t("modules:install.check")}
            </Button>
          )}
        </footer>
      </div>
    </Overlay>
  );
}
