/**
 * An external module page (panel or settings section) in an isolated iframe:
 * `sandbox="allow-scripts"` (never `allow-same-origin`), served from the
 * `orkestr-module` scheme with the module CSP, no Tauri, no network. The
 * bridge ({@link createModuleBridge}) checks every message (source + opaque
 * origin) and every call against the manifest permissions.
 */
import type { ModuleManifest, ModuleView } from "@orkestr/module-sdk";
import { useEffect, useMemo, useRef } from "react";

import { getClient } from "../../core/client";
import { currentLanguage, i18n, t as translate, useT } from "../../i18n";
import { useNotificationsStore } from "../notifications/notificationsStore";
import { createModuleBridge, type ModuleBridgeClient, type ModuleNotification } from "./bridge";
import { currentTheme, entryOf, MODULE_SANDBOX, moduleFrameUrl } from "./frame";
// `mc-error` (shared error strip) is defined with the Mission Control styles.
import "../../panels/MissionControl/missionControl.css";

export interface ModuleFrameProps {
  manifest: ModuleManifest;
  view: ModuleView;
  /** Test seam (defaults to the core client). */
  client?: ModuleBridgeClient;
  /** Where notifications go (defaults to the notification center). */
  onNotify?: (n: ModuleNotification) => void;
  /** Test seam: URL of an entry page. */
  urlFor?: (moduleId: string, entry: string) => string;
}

const coreBridgeClient: ModuleBridgeClient = {
  call: (method, params) => getClient().call(method as never, params as never),
  subscribe: (topics, handler) => getClient().subscribe(topics, handler),
};

function defaultNotify(n: ModuleNotification, moduleName: string): void {
  useNotificationsStore.getState().notify("Info", translate("moduleHost:notify.from", { module: moduleName, title: n.title }), n.body ?? "");
}

export function ModuleFrame({ manifest, view, client, onNotify, urlFor }: ModuleFrameProps) {
  const { t } = useT("moduleHost");
  const ref = useRef<HTMLIFrameElement>(null);
  const entry = entryOf(manifest, view);
  const src = useMemo(() => (entry ? (urlFor ?? moduleFrameUrl)(manifest.id, entry) : null), [entry, manifest.id, urlFor]);
  const onNotifyRef = useRef(onNotify);
  onNotifyRef.current = onNotify;
  const permissionsKey = JSON.stringify(manifest.permissions);

  useEffect(() => {
    if (!src) return undefined;
    const bridge = createModuleBridge({
      manifest: { id: manifest.id, permissions: JSON.parse(permissionsKey) as ModuleManifest["permissions"] },
      view: { kind: view.kind, id: view.id },
      locale: () => currentLanguage(),
      theme: () => currentTheme(),
      target: () => ref.current?.contentWindow ?? null,
      client: client ?? coreBridgeClient,
      onNotify: (n) => (onNotifyRef.current ? onNotifyRef.current(n) : defaultNotify(n, manifest.name)),
    });
    const listener = (e: MessageEvent) => bridge.handle(e);
    window.addEventListener("message", listener);
    const observer = new MutationObserver(() => bridge.sendTheme());
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style", "data-theme"] });
    const onLanguage = () => bridge.sendLocale();
    i18n.on("languageChanged", onLanguage);
    return () => {
      window.removeEventListener("message", listener);
      observer.disconnect();
      i18n.off("languageChanged", onLanguage);
      bridge.dispose();
    };
  }, [src, manifest.id, manifest.name, permissionsKey, view.kind, view.id, client]);

  if (!src) {
    return (
      <div className="mc-error" role="alert">
        {t("frame.noEntry", { module: manifest.name, view: view.id })}
      </div>
    );
  }
  return (
    <iframe
      ref={ref}
      className="module-frame"
      title={t("frame.title", { module: manifest.name, view: view.id })}
      sandbox={MODULE_SANDBOX}
      src={src}
      allow=""
      referrerPolicy="no-referrer"
      style={{ border: 0, width: "100%", height: "100%", display: "block" }}
      data-module-frame={manifest.id}
    />
  );
}
