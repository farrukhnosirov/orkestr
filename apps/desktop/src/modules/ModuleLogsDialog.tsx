/**
 * Backend log of an external module: the recent stdout / stderr lines
 * (`modules.logs`), then new lines live (`ModuleLog` events, batched by the
 * core and applied at most every `LIVE_LOG_INTERVAL_MS`).
 */
import "../panels/Marketplace/marketplace.css";
import "./modules.css";

import { Button } from "@orkestr/ui";
import { RefreshCw, ScrollText, X } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState } from "react";

import { Overlay } from "../components/Overlay";
import { useT } from "../i18n";
import { describeError } from "../i18n/errors";
import { followModuleLog, MAX_MODULE_LOG_LINES, type ModuleLogLine, modulesApi } from "./externalApi";

export function ModuleLogsDialog({ moduleId, name, onClose }: { moduleId: string; name: string; onClose: () => void }) {
  const { t } = useT(["modules", "common"]);
  const titleId = useId();
  const [lines, setLines] = useState<ModuleLogLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [dropped, setDropped] = useState(0);
  // Live lines are ignored while a snapshot loads (the snapshot has them).
  const loading = useRef(false);
  const textRef = useRef<HTMLPreElement | null>(null);
  const stickToEnd = useRef(true);

  const load = useCallback(async () => {
    setBusy(true);
    loading.current = true;
    try {
      setLines(await modulesApi.logs(moduleId));
      setDropped(0);
      setError(null);
    } catch (e) {
      setError(describeError(e));
    } finally {
      loading.current = false;
      setBusy(false);
    }
  }, [moduleId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(
    () =>
      followModuleLog(moduleId, (fresh, skipped) => {
        if (loading.current) return;
        setLines((prev) => [...(prev ?? []), ...fresh].slice(-MAX_MODULE_LOG_LINES));
        if (skipped > 0) setDropped((d) => d + skipped);
      }),
    [moduleId],
  );

  // Follow the end of the log unless the user scrolled up.
  useEffect(() => {
    const el = textRef.current;
    if (el && stickToEnd.current) el.scrollTop = el.scrollHeight;
  }, [lines]);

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
          {dropped > 0 && <p className="mp-muted">{t("modules:logs.dropped", { count: dropped })}</p>}
          {lines !== null && lines.length > 0 && (
            <pre
              ref={textRef}
              className="mod-logs__text"
              aria-label={t("modules:logs.title", { name })}
              aria-live="polite"
              onScroll={(e) => {
                const el = e.currentTarget;
                stickToEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
              }}
            >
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
