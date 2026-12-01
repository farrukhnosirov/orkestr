import type { DeviceRecord } from "@orkestr/client";
import { Button } from "@orkestr/ui";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { useDeps } from "../deps";
import { disablePush, enablePush, pushSupported, syncPush } from "../push";
import { errorText } from "../modules";
import { type RemoteClient, callWithStepUp, errorCode } from "../remote";

/** Device settings: Web Push toggle, step-up key, forget device. */
export function SettingsPanel({
  client,
  device,
  onForget,
  pushEnabled = true,
}: {
  client: RemoteClient;
  device: DeviceRecord;
  onForget: () => void;
  /** Web Push is served by the core (`push.*` belongs to the remote-access module). */
  pushEnabled?: boolean;
}) {
  const { t } = useTranslation();
  const { gateway, registerStepUp, stepUp } = useDeps();
  const [push, setPush] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** null → no confirmation shown; "confirm" → asking; "revokeFailed" → the core did not revoke. */
  const [forgetStep, setForgetStep] = useState<null | "confirm" | "revokeFailed">(null);
  const supported = pushSupported();
  const isAdmin = device.role === "admin";

  // "On" means the core has this browser's subscription, not just that the browser has one.
  useEffect(() => {
    if (!pushEnabled) return undefined;
    let alive = true;
    syncPush(client).then(
      (on) => alive && setPush(on),
      () => alive && setPush(false),
    );
    return () => {
      alive = false;
    };
  }, [client, pushEnabled]);

  const message = (e: unknown) => {
    const c = e instanceof Error && !("code" in e) ? e.message : errorCode(e);
    if (c === "module_disabled") return errorText(t, e);
    return t(`settings.error.${c}`, { defaultValue: t(`errors.${c}`, { defaultValue: t("errors.internal") }) });
  };

  const act = async (fn: () => Promise<string>) => {
    setBusy(true);
    setMsg(null);
    try {
      setMsg(await fn());
    } catch (e) {
      setMsg(message(e));
    } finally {
      setBusy(false);
    }
  };

  /**
   * An admin browser first revokes itself on the core (other roles cannot:
   * `devices.revoke` is admin-only), then the local key is deleted.
   */
  const forget = async () => {
    if (!isAdmin) {
      onForget();
      return;
    }
    setBusy(true);
    setMsg(null);
    try {
      await callWithStepUp(client, "devices.revoke", { deviceId: device.deviceId }, stepUp);
      onForget();
    } catch (e) {
      // Revoking itself drops this very session, often before the answer arrives.
      if (errorCode(e) === "disconnected" || errorCode(e) === "closed") {
        onForget();
        return;
      }
      setMsg(t("settings.revokeFailed", { error: message(e) }));
      setForgetStep("revokeFailed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label={t("tabs.settings")} className="web-stack">
      <p className="web-muted">
        {t("settings.device", { name: device.deviceName, role: device.role ?? "?" })}
      </p>
      {pushEnabled && (
        <label className="web-switch">
          <input
            type="checkbox"
            role="switch"
            checked={push}
            disabled={!supported || busy}
            onChange={(e) => {
              const on = e.target.checked;
              void act(async () => {
                if (on) await enablePush(client, gateway);
                else await disablePush(client);
                setPush(on);
                return on ? t("settings.pushOn") : t("settings.pushOff");
              });
            }}
          />
          <span>{supported ? t("settings.push") : t("settings.pushUnsupported")}</span>
        </label>
      )}
      {pushEnabled && push && (
        <Button size="sm" disabled={busy} onClick={() => void act(async () => {
          const r = await client.call("push.test", {});
          return t("settings.testSent", { count: r.sent });
        })}>
          {t("settings.pushTest")}
        </Button>
      )}
      <Button size="sm" disabled={busy} onClick={() => void act(async () => {
        const credential = await registerStepUp(device);
        await client.call("devices.registerStepUp", { credential } as never);
        return t("settings.stepUpDone");
      })}>
        {t("settings.stepUp")}
      </Button>
      {msg && <p role="status">{msg}</p>}
      <div className="web-sep web-stack">
        {forgetStep === null && (
          <Button size="sm" variant="danger" disabled={busy} onClick={() => setForgetStep("confirm")}>
            {t("settings.forget")}
          </Button>
        )}
        {forgetStep === "confirm" && (
          <>
            <p>{isAdmin ? t("settings.forgetConfirmAdmin") : t("settings.forgetConfirm")}</p>
            <div className="web-actions">
              <Button size="sm" variant="danger" loading={busy} onClick={() => void forget()}>
                {t("settings.forget")}
              </Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setForgetStep(null)}>
                {t("common.cancel")}
              </Button>
            </div>
          </>
        )}
        {forgetStep === "revokeFailed" && (
          <div className="web-actions">
            <Button size="sm" variant="danger" onClick={onForget}>
              {t("settings.forgetLocalOnly")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setForgetStep(null)}>
              {t("common.cancel")}
            </Button>
          </div>
        )}
      </div>
    </section>
  );
}
