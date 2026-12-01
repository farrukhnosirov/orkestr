/** Backend log of an external module (`modules.logs`): recent stdout / stderr lines. */
import "../panels/Marketplace/marketplace.css";
import "./modules.css";

import { Button } from "@orkestr/ui";
import { RefreshCw, ScrollText, X } from "lucide-react";
import { useCallback, useEffect, useId, useState } from "react";

import { Overlay } from "../components/Overlay";
import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { type ModuleLogLine, modulesApi } from "./externalApi";

export function ModuleLogsDialog({ moduleId, name, onClose }: { moduleId: string; name: string; onClose: () => void }) {
  const { t } = useT(["modules", "common"]);
  const titleId = useId();
  const [lines, setLines] = useState<ModuleLogLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setBusy(true);
    try {
      setLines(await modulesApi.logs(moduleId));
      setError(null);
    } catch (e) {
      setError(describeError(e));
    } finally {
      setBusy(false);
    }
  }, [moduleId]);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <Overlay onDismiss={onClose}>
      <div
        className="dialog mp-dialog mod-logs"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            onClose();
          }
        }}
      >
        <header className="dialog__header">
          <div className="dialog__icon">
            <ScrollText size={18} />
          </div>
          <div>
            <h2 id={titleId} className="dialog__title">
              {t("modules:logs.title", { name })}
            </h2>
            <p className="dialog__subtitle">{moduleId}</p>
          </div>
          <button type="button" className="dialog__close" aria-label={t("common:actions.close")} onClick={onClose}>
            <X size={16} />
          </button>
        </header>
        <div className="dialog__body">
          {error && (
            <p className="mp-error" role="alert">
              {error}
            </p>
          )}
          {lines !== null && lines.length === 0 && !error && <p className="mp-muted">{t("modules:logs.empty")}</p>}
          {lines !== null && lines.length > 0 && (
            <pre className="mod-logs__text" aria-label={t("modules:logs.title", { name })}>
              {lines.map((l, i) => (
                <span key={i} className={l.stream === "stderr" ? "mod-logs__line mod-logs__line--err" : "mod-logs__line"}>
                  {l.line}
                  {"\n"}
                </span>
              ))}
            </pre>
          )}
        </div>
        <footer className="dialog__footer">
          <Button variant="ghost" leftIcon={<RefreshCw size={14} />} loading={busy} onClick={() => void load()}>
            {t("modules:logs.refresh")}
          </Button>
          <Button variant="primary" onClick={onClose}>
            {t("common:actions.close")}
          </Button>
        </footer>
      </div>
    </Overlay>
  );
}
