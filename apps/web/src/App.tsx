import type { DeviceRecord } from "@orkestr/client";
import { Button, Spinner } from "@orkestr/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useDeps } from "./deps";
import type { AuthState } from "./gateway";
import { REFUSED_CODES, type RemoteClient, errorCode } from "./remote";
import { Login } from "./screens/Login";
import { Pairing } from "./screens/Pairing";
import { Workspace } from "./screens/Workspace";

type View =
  | { kind: "loading" }
  | { kind: "offline" }
  | { kind: "storageFailed" }
  | { kind: "login"; state: AuthState }
  | { kind: "pairing" }
  | { kind: "connecting"; device: DeviceRecord }
  | { kind: "connectFailed"; device: DeviceRecord; reason: string }
  | { kind: "workspace"; device: DeviceRecord; client: RemoteClient };

/** Live link to the core while the workspace is shown. */
export type LinkState = "open" | "reconnecting";

/** Web client shell: login → pairing (first time) → E2E connection → workspace. */
export function App() {
  const { t } = useTranslation();
  const deps = useDeps();
  const [view, setView] = useState<View>({ kind: "loading" });
  const [token, setToken] = useState<string | undefined>(undefined);
  const [link, setLink] = useState<LinkState>("open");
  const [confirmForget, setConfirmForget] = useState(false);
  /** The client whose state changes still drive the UI (null after logout / forget / failure). */
  const live = useRef<RemoteClient | null>(null);
  /** The core's handshake refusal for the current connection attempt. */
  const refusal = useRef<string | null>(null);
  const checkingSession = useRef(false);

  const showGatewayState = () =>
    deps.gateway.state().then(
      (state) => {
        if (state.authenticated) return true;
        setView({ kind: "login", state });
        return false;
      },
      () => {
        setView({ kind: "offline" });
        return false;
      },
    );

  /** Connection failed or was closed for good: say why and offer the way out. */
  const failed = async (device: DeviceRecord, code: string) => {
    if (!REFUSED_CODES.has(code)) {
      // An expired gateway session also looks like "cannot reach the core".
      const state = await deps.gateway.state().catch(() => null);
      if (state && !state.authenticated) {
        setView({ kind: "login", state });
        return;
      }
    }
    setConfirmForget(false);
    setView({ kind: "connectFailed", device, reason: code });
  };

  /** While reconnecting, a lost gateway session sends the user back to sign-in. */
  const checkSession = async (client: RemoteClient) => {
    if (checkingSession.current) return;
    checkingSession.current = true;
    try {
      const state = await deps.gateway.state().catch(() => null);
      if (state && !state.authenticated && live.current === client) {
        live.current = null;
        client.close();
        setView({ kind: "login", state });
      }
    } finally {
      checkingSession.current = false;
    }
  };

  const connect = async (device: DeviceRecord, sessionToken = token) => {
    setView({ kind: "connecting", device });
    refusal.current = null;
    let client: RemoteClient;
    try {
      client = await deps.connect(device, sessionToken, {
        onHandshakeError: (code) => {
          refusal.current = code;
        },
      });
    } catch (e) {
      await failed(device, errorCode(e));
      return;
    }
    live.current = client;
    setLink("open");
    client.onStateChange?.((state, error) => {
      if (live.current !== client) return;
      if (state === "open") setLink("open");
      else if (state === "closed") {
        if (!error) return;
        live.current = null;
        client.close();
        const why = refusal.current && REFUSED_CODES.has(refusal.current) ? refusal.current : error.code;
        void failed(device, why);
      } else if (state !== "idle") {
        setLink("reconnecting");
        if (state === "reconnecting") void checkSession(client);
      }
    });
    setView({ kind: "workspace", device, client });
  };

  const afterLogin = async (sessionToken?: string) => {
    let devices: DeviceRecord[];
    try {
      devices = await deps.store.list();
    } catch {
      // IndexedDB unavailable (private mode, blocked site data): the device key cannot be kept.
      setView({ kind: "storageFailed" });
      return;
    }
    const device = devices.find((d) => d.gatewayUrl.replace(/\/+$/, "") === deps.gateway.url.replace(/\/+$/, "")) ?? devices[0];
    if (device) await connect(device, sessionToken);
    else setView({ kind: "pairing" });
  };

  const start = () => {
    setView({ kind: "loading" });
    void showGatewayState().then((ok) => {
      if (ok) void afterLogin();
    });
  };

  const forget = (device: DeviceRecord) => {
    live.current = null;
    setConfirmForget(false);
    setView({ kind: "loading" });
    void deps.store.delete(device.id).then(
      () => setView({ kind: "pairing" }),
      () => setView({ kind: "storageFailed" }),
    );
  };

  useEffect(() => {
    start();
    // Run once on mount.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  switch (view.kind) {
    case "loading":
    case "connecting":
      return (
        <main className="web-center">
          <Spinner label={view.kind === "loading" ? t("common.loading") : t("app.connecting")} />
        </main>
      );
    case "offline":
      return (
        <main className="web-center web-stack">
          <p role="alert">{t("app.offline")}</p>
          <Button onClick={start}>{t("common.retry")}</Button>
        </main>
      );
    case "storageFailed":
      return (
        <main className="web-center web-stack">
          <p role="alert">{t("app.storageFailed")}</p>
          <Button onClick={() => void afterLogin(token)}>{t("common.retry")}</Button>
        </main>
      );
    case "login":
      return (
        <Login
          state={view.state}
          onLoggedIn={(r) => {
            setToken(r.token);
            void afterLogin(r.token);
          }}
        />
      );
    case "pairing":
      return <Pairing onPaired={(d) => void connect(d)} />;
    case "connectFailed": {
      const refused = REFUSED_CODES.has(view.reason);
      return (
        <main className="web-center">
          <div className="web-card web-stack">
            <p role="alert">{refused ? t(`app.refused.${view.reason}`) : t("app.connectFailed")}</p>
            {refused && <p className="web-muted">{t("app.refusedHint")}</p>}
            <Button variant={refused ? "ghost" : "primary"} onClick={() => void connect(view.device)}>
              {t("common.retry")}
            </Button>
            <div className="web-sep web-stack">
              {confirmForget ? (
                <>
                  <p>{t("app.forgetConfirm")}</p>
                  <div className="web-actions">
                    <Button variant="danger" onClick={() => forget(view.device)}>
                      {t("settings.forget")}
                    </Button>
                    <Button variant="ghost" onClick={() => setConfirmForget(false)}>
                      {t("common.cancel")}
                    </Button>
                  </div>
                </>
              ) : (
                <Button variant={refused ? "primary" : "ghost"} onClick={() => setConfirmForget(true)}>
                  {refused ? t("app.pairAgain") : t("settings.forget")}
                </Button>
              )}
            </div>
          </div>
        </main>
      );
    }
    case "workspace":
      return (
        <Workspace
          client={view.client}
          device={view.device}
          link={link}
          onLogout={() => {
            live.current = null;
            view.client.close();
            setView({ kind: "loading" });
            void deps.gateway
              .logout()
              .catch(() => undefined)
              .then(() => deps.gateway.state())
              .then(
                (state) => setView({ kind: "login", state }),
                () => setView({ kind: "offline" }),
              );
          }}
          onForget={() => {
            view.client.close();
            forget(view.device);
          }}
        />
      );
  }
}
