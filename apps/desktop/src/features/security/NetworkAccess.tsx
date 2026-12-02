import type { NetworkAccessMode, NetworkPolicyResult } from "@orkestr/protocol";
import { Button, Spinner } from "@orkestr/ui";
import { clsx } from "clsx";
import { Globe, Plus, ShieldAlert, X } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";

import { maybeClient } from "../../core/client";
import { useT } from "../../i18n";
import { useAppStore } from "../../store/app";
import { errorMessage, useSecurityStore } from "./store";

/** The agent internet access modes, in display order (ADR-0059). */
export const NETWORK_MODES: readonly NetworkAccessMode[] = ["Off", "Ask", "Allowlist", "All"];

/** Light client-side check of a domain entry (the core normalizes and validates). */
export function domainInputError(value: string): "empty" | "spaces" | "wildcard" | null {
  const v = value.trim();
  if (!v) return "empty";
  if (/\s/.test(v)) return "spaces";
  const rest = v.startsWith("*.") ? v.slice(2) : v;
  if (rest.includes("*")) return "wildcard";
  return null;
}

/**
 * Settings → Security & permissions → Agent internet access: the project's
 * policy for agents' web tools (Claude Code WebFetch / WebSearch, the native
 * `web_fetch`). Only the user changes it; every change is audited.
 */
export function NetworkAccessSettings({ projectId }: { projectId: string }) {
  const ready = useAppStore((s) => s.connection.state === "open");
  const networkToolsDisabled = useSecurityStore((s) => s.flags.networkToolsDisabled);
  const { t } = useT("security");
  const [state, setState] = useState<NetworkPolicyResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState("");
  const [draftError, setDraftError] = useState<string | null>(null);
  /** The project the shown policy belongs to: a late answer for another project is dropped. */
  const current = useRef(projectId);
  current.current = projectId;

  const load = useCallback(async () => {
    const c = maybeClient();
    if (!c) return;
    try {
      const r = await c.call("permissions.getNetworkPolicy", { projectId });
      if (current.current !== projectId) return;
      setState(r);
      setError(null);
    } catch (e) {
      if (current.current === projectId) setError(errorMessage(e));
    }
  }, [projectId]);

  useEffect(() => {
    setState(null);
    setError(null);
    setDraft("");
    setDraftError(null);
  }, [projectId]);

  useEffect(() => {
    if (ready) void load();
  }, [ready, load, networkToolsDisabled]);

  const save = async (mode: NetworkAccessMode, domains: string[]): Promise<boolean> => {
    const c = maybeClient();
    if (!c) return false;
    setBusy(true);
    setError(null);
    try {
      const r = await c.call("permissions.setNetworkPolicy", { projectId, policy: { mode, domains } });
      if (current.current === projectId) setState(r);
      return true;
    } catch (e) {
      setError(errorMessage(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const addDomain = async (e: FormEvent) => {
    e.preventDefault();
    if (!state) return;
    const problem = domainInputError(draft);
    if (problem) {
      setDraftError(t(`network.domainError.${problem}`));
      return;
    }
    setDraftError(null);
    if (await save(state.policy.mode, [...state.policy.domains, draft.trim()])) setDraft("");
  };

  if (!state && !error) return <Spinner label={t("network.loading")} />;
  const policy = state?.policy;
  const showList = policy && (policy.mode === "Ask" || policy.mode === "Allowlist");
  return (
    <div className="sec-network">
      <div role="radiogroup" aria-label={t("network.title")} className="sec-modes__group">
        {NETWORK_MODES.map((id) => {
          const selected = policy?.mode === id;
          return (
            <button
              key={id}
              type="button"
              role="radio"
              aria-checked={selected}
              className={clsx("sec-mode", selected && "sec-mode--selected")}
              disabled={busy || !policy}
              onClick={() => policy && !selected && void save(id, policy.domains)}
            >
              <span className="sec-mode__label">{t(`network.mode.${id}`)}</span>
              <span className="sec-mode__desc">{t(`network.modeHint.${id}`)}</span>
            </button>
          );
        })}
      </div>
      {state?.networkToolsDisabled && (
        <p className="sec-hint" role="status">
          <ShieldAlert size={13} /> {t("network.emergencyOverride")}
        </p>
      )}
      {showList && policy && (
        <div className="sec-network__domains">
          <p className="sec-muted">{policy.mode === "Ask" ? t("network.rememberedHint") : t("network.allowlistHint")}</p>
          {policy.domains.length === 0 ? (
            <p className="sec-muted">{policy.mode === "Ask" ? t("network.noRemembered") : t("network.emptyAllowlist")}</p>
          ) : (
            <ul className="sec-network__list" aria-label={t("network.domainsLabel")}>
              {policy.domains.map((d) => (
                <li key={d} className="sec-network__chip">
                  <Globe size={12} aria-hidden="true" />
                  <code>{d}</code>
                  <button
                    type="button"
                    className="sec-network__remove"
                    aria-label={t("network.removeDomain", { domain: d })}
                    disabled={busy}
                    onClick={() => void save(policy.mode, policy.domains.filter((x) => x !== d))}
                  >
                    <X size={12} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {showList && (
        <form className="sec-network__add" onSubmit={(e) => void addDomain(e)} aria-label={t("network.addAria")}>
          <label className="sec-network__field">
            <span className="sr-only">{t("network.domainLabel")}</span>
            <input
              className="sec-input"
              placeholder={t("network.domainPlaceholder")}
              value={draft}
              maxLength={253}
              disabled={busy}
              onChange={(e) => {
                setDraft(e.target.value);
                setDraftError(null);
              }}
            />
          </label>
          <Button type="submit" size="sm" leftIcon={<Plus size={14} />} loading={busy} disabled={!draft.trim()}>
            {t("network.addDomain")}
          </Button>
          {draftError && (
            <p className="sec-error sec-rule-form__full" role="alert">
              {draftError}
            </p>
          )}
        </form>
      )}
      <p className="sec-muted sec-network__note">{t("network.toolsNote")}</p>
      {error && (
        <p className="sec-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
