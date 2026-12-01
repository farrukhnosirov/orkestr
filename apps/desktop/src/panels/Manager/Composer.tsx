/**
 * Message composer: Enter sends, Shift+Enter inserts a newline, Ctrl/⌘+Enter
 * always sends. Shows the attachment from "Ask Manager about selection" and,
 * in Expert mode (§53), per-request model / budget / parallelism / time
 * limit controls.
 */
import type { ChatAttachment, ManagerRequestOptions, ModelRef } from "@orkestr/protocol";
import { Button, IconButton, Kbd } from "@orkestr/ui";
import { ClipboardList, FileCode, SendHorizontal, Square, X } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { Trans } from "react-i18next";

import { ModelPicker, useProvidersLive } from "../../features/providers";
import { useT } from "../../i18n";
import { COMPOSER_MAX_PX, EMPTY_EXPERT, type ExpertFields, attachmentLabel, buildOptions, composerKeyAction } from "./model";

export interface ComposerProps {
  disabled: boolean;
  busy: boolean;
  expert: boolean;
  focusNonce: number;
  text: string;
  onText: (text: string) => void;
  attachment: ChatAttachment | null;
  onClearAttachment: () => void;
  onSend: (text: string, options: ManagerRequestOptions | undefined) => Promise<boolean>;
  /** AI Product Manager mode (§9): the text is an idea for a product breakdown, not a chat message. */
  pmMode?: boolean;
  onTogglePm?: () => void;
  /** Largest auto-grow height of the input (px); smaller in a short panel. */
  maxInputPx?: number;
  /** Short panel: the static keyboard / PM hint is left out (errors and progress still show). */
  compact?: boolean;
  /** Stops the reply being streamed; while `busy`, a Stop button replaces Send. */
  onStop?: () => void;
  stopping?: boolean;
}

const MAX = 20_000;

export function Composer({
  disabled,
  busy,
  expert,
  focusNonce,
  text,
  onText,
  attachment,
  onClearAttachment,
  onSend,
  pmMode = false,
  onTogglePm,
  maxInputPx = COMPOSER_MAX_PX,
  compact = false,
  onStop,
  stopping = false,
}: ComposerProps) {
  const { t } = useT("manager");
  const area = useRef<HTMLTextAreaElement>(null);
  const [fields, setFields] = useState<ExpertFields>(EMPTY_EXPERT);
  const [model, setModel] = useState<ModelRef | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const { providers } = useProvidersLive();

  useEffect(() => {
    if (focusNonce > 0) area.current?.focus();
  }, [focusNonce]);

  // Auto-grow up to ~10 lines (fewer in a short panel).
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.maxHeight = `${maxInputPx}px`;
    el.style.height = `${Math.min(el.scrollHeight, maxInputPx)}px`;
  }, [text, maxInputPx]);

  const canSend = !disabled && !busy && !sending && text.trim().length > 0 && text.length <= MAX;

  const send = async () => {
    if (!canSend) return;
    let options: ManagerRequestOptions | undefined;
    if (expert) {
      const built = buildOptions(fields, model);
      if (built.error) {
        setError(built.error);
        return;
      }
      options = built.options;
    }
    setError(null);
    setSending(true);
    try {
      await onSend(text.trim(), options);
    } finally {
      setSending(false);
      area.current?.focus();
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const action = composerKeyAction({ key: e.key, shiftKey: e.shiftKey, ctrlKey: e.ctrlKey, metaKey: e.metaKey, isComposing: e.nativeEvent.isComposing });
    if (action === "send") {
      e.preventDefault();
      void send();
    }
  };

  const field = (key: keyof ExpertFields, label: string, placeholder: string) => (
    <label className="mgr-expert__field">
      <span>{label}</span>
      <input
        className="mgr-input"
        inputMode="decimal"
        placeholder={placeholder}
        value={fields[key]}
        onChange={(e) => setFields((f) => ({ ...f, [key]: e.target.value }))}
      />
    </label>
  );

  return (
    <div className="mgr-composer">
      {expert && (
        <div className="mgr-expert" role="group" aria-label={t("composer.expertGroup")}>
          <ModelPicker label={t("composer.model")} value={model} onChange={setModel} providers={providers} allowNone />
          {field("budgetUsd", t("composer.budget"), t("composer.budgetPlaceholder"))}
          {field("maxParallelAgents", t("composer.parallel"), t("composer.parallelPlaceholder"))}
          {field("timeLimitMins", t("composer.timeLimit"), t("composer.timeLimitPlaceholder"))}
        </div>
      )}
      {attachment && (
        <div className="mgr-attachment">
          <FileCode size={13} aria-hidden="true" />
          <span title={attachment.text.slice(0, 400)}>{attachmentLabel(attachment)}</span>
          <IconButton size="sm" label={t("composer.removeAttachment")} icon={<X size={12} />} onClick={onClearAttachment} />
        </div>
      )}
      <div className="mgr-composer__row">
        {onTogglePm && (
          <IconButton
            label={pmMode ? t("composer.pmModeOff") : t("composer.pmModeOn")}
            icon={<ClipboardList size={15} />}
            active={pmMode}
            aria-pressed={pmMode}
            disabled={disabled}
            onClick={onTogglePm}
            tooltip="top"
          />
        )}
        <textarea
          ref={area}
          className="mgr-composer__input"
          rows={1}
          value={text}
          maxLength={MAX}
          disabled={disabled}
          aria-label={t("composer.inputLabel")}
          placeholder={disabled ? t("composer.placeholderNoProject") : pmMode ? t("composer.placeholderPm") : t("composer.placeholder")}
          onChange={(e) => onText(e.target.value)}
          onKeyDown={onKeyDown}
        />
        {busy && onStop ? (
          <Button variant="danger" leftIcon={<Square size={13} />} loading={stopping} disabled={stopping} onClick={onStop}>
            {t("composer.stop")}
          </Button>
        ) : (
          <Button variant="primary" leftIcon={<SendHorizontal size={14} />} disabled={!canSend} loading={sending} onClick={() => void send()} aria-label={t("composer.send")}>
            {pmMode ? t("composer.sendPm") : t("composer.send")}
          </Button>
        )}
      </div>
      {(!compact || error || busy) && (
      <div className="mgr-composer__hint">
        {error ? (
          <span className="mgr-error" role="alert">
            {error}
          </span>
        ) : busy ? (
          <span className="mgr-muted">{pmMode ? t("composer.pmThinking") : t("composer.answering")}</span>
        ) : pmMode ? (
          <span className="mgr-muted">{t("composer.pmHint")}</span>
        ) : (
          <span className="mgr-muted">
            <Trans t={t} i18nKey="composer.hint" components={{ kbd: <Kbd /> }} />
          </span>
        )}
      </div>
      )}
    </div>
  );
}
