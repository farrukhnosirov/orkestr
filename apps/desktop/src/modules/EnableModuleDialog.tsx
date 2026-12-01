/**
 * After a marketplace install of an external module (kind `Module`): the
 * module is installed disabled; this prompt shows what it asks for and adds
 * and enables it only on the user's explicit "Enable".
 */
import "../panels/Marketplace/marketplace.css";
import "./modules.css";

import { Button } from "@orkestr/ui";
import { ShieldCheck, X } from "lucide-react";
import { useId, useState } from "react";

import { Overlay } from "../components/Overlay";
import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { ModuleManifestSummary } from "./ModuleManifestSummary";
import { installedManifest } from "./external";
import { moduleName } from "./names";
import { setModuleEnabled, useModulesStore } from "./store";

export function EnableModuleDialog({ moduleId, onClose, onEnabled }: { moduleId: string; onClose: () => void; onEnabled?: () => void }) {
  const { t } = useT(["modules", "common"]);
  const titleId = useId();
  const manifest = useModulesStore((s) => installedManifest(moduleId, s));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = manifest?.name ?? moduleName(moduleId);

  const enable = async () => {
    setBusy(true);
    setError(null);
    try {
      await setModuleEnabled(moduleId, true, false);
      onEnabled?.();
      onClose();
    } catch (e) {
      setError(describeError(e));
      setBusy(false);
    }
  };

  return (
    <Overlay onDismiss={() => !busy && onClose()}>
      <div
        className="dialog mp-dialog mod-install"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !busy) {
            e.stopPropagation();
            onClose();
          }
        }}
      >
        <header className="dialog__header">
          <div className="dialog__icon">
            <ShieldCheck size={18} />
          </div>
          <div>
            <h2 id={titleId} className="dialog__title">
              {t("modules:enablePrompt.title", { name })}
            </h2>
            <p className="dialog__subtitle">{t("modules:enablePrompt.subtitle")}</p>
          </div>
          <button type="button" className="dialog__close" aria-label={t("common:actions.close")} disabled={busy} onClick={onClose}>
            <X size={16} />
          </button>
        </header>
        <div className="dialog__body">
          <div className="mod-install__preview">
            {manifest ? <ModuleManifestSummary manifest={manifest} /> : <p className="mp-muted">{t("modules:section.loading")}</p>}
          </div>
          {error && (
            <p className="mp-error" role="alert">
              {error}
            </p>
          )}
        </div>
        <footer className="dialog__footer">
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            {t("modules:enablePrompt.later")}
          </Button>
          <Button variant="primary" loading={busy} disabled={!manifest} onClick={() => void enable()}>
            {t("modules:actions.enable")}
          </Button>
        </footer>
      </div>
    </Overlay>
  );
}
