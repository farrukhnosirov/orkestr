/**
 * Module-aware panel body: a panel of a disabled module renders a "Module
 * disabled" placeholder (with "Enable") instead of its code; an enabled one
 * loads lazily behind a themed skeleton. While the module state is still
 * unknown, module panels wait on the skeleton so a disabled module's code
 * never runs.
 */
import { Button, EmptyState, Skeleton, SkeletonLines } from "@orkestr/ui";
import { Hourglass, PackageX, PlugZap, Power, ShieldAlert } from "lucide-react";
import { type ReactNode, Suspense, useState } from "react";

import { useT } from "../i18n";
import { useSettingsStore } from "../features/settings/settingsStore";
import type { PanelDefinition } from "../panels/types";
import { enableModule, restartExternalModule } from "./actions";
import type { BuiltinModuleId } from "./catalog";
import { hasBackend, isExternalActive, quarantineReason } from "./external";
import { moduleName } from "./names";
import { modulesSettled, useModuleEnabled, useModulesStore } from "./store";
import "./modules.css";

/** Themed loading skeleton of a panel (header strip + content lines). */
export function PanelSkeleton({ title }: { title?: string }) {
  const { t } = useT("modules");
  return (
    <div className="mod-skeleton" data-testid="panel-skeleton">
      <div className="mod-skeleton__head" aria-hidden="true">
        <Skeleton width={120} height={14} shape="pill" />
        <Skeleton width={64} height={14} shape="pill" />
      </div>
      <SkeletonLines lines={5} label={title ? t("loadingPanel", { title }) : t("section.loading")} />
    </div>
  );
}

/** "Module «X» is disabled" with Enable / Open Settings → Modules. */
export function ModuleDisabledPlaceholder({ module, title }: { module: BuiltinModuleId | string; title?: string }) {
  const { t } = useT("modules");
  const [busy, setBusy] = useState(false);
  const name = moduleName(module);
  return (
    <EmptyState
      className="mod-disabled"
      icon={<PlugZap size={28} />}
      title={t("disabled.message", { name })}
      description={title ? t("disabled.placeholderBody", { title }) : t("disabled.hint")}
      action={
        <div className="mod-disabled__actions">
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void enableModule(module).finally(() => setBusy(false));
            }}
          >
            {t("actions.enable")}
          </Button>
          <Button variant="ghost" onClick={() => useSettingsStore.getState().openSettings("modules")}>
            {t("disabled.openSettings")}
          </Button>
        </div>
      }
    />
  );
}

/**
 * Gate for any module-owned UI: children while the module is enabled, the
 * placeholder when it is disabled, the skeleton while the state is unknown.
 */
export function ModuleGate({ module, title, children }: { module: BuiltinModuleId | undefined; title?: string; children: ReactNode }) {
  const enabled = useModuleEnabled(module);
  const settled = useModulesStore((s) => modulesSettled(s));
  if (module && !settled) return <PanelSkeleton {...(title ? { title } : {})} />;
  if (module && !enabled) return <ModuleDisabledPlaceholder module={module} {...(title ? { title } : {})} />;
  return <>{children}</>;
}

/** Placeholder of an external module that is enabled but not running (stopped, failed, quarantined). */
function ExternalNotRunning({ moduleId, title }: { moduleId: string; title?: string }) {
  const { t } = useT("modules");
  const info = useModulesStore((s) => s.modules.find((m) => m.id === moduleId));
  useModulesStore((s) => s.installed[moduleId]);
  const [busy, setBusy] = useState(false);
  const name = moduleName(moduleId, info);
  const reason = quarantineReason(info);
  const canStart = hasBackend(info);
  const restart = () => {
    setBusy(true);
    void restartExternalModule(moduleId).finally(() => setBusy(false));
  };
  return (
    <EmptyState
      className="mod-disabled"
      icon={reason !== null ? <ShieldAlert size={28} /> : <Power size={28} />}
      title={reason !== null ? t("external.quarantinedTitle", { name }) : t("external.notRunningTitle", { name })}
      description={
        reason !== null
          ? t("external.quarantinedBody", { reason: reason || t("external.noReason") })
          : title
            ? t("external.notRunningBody", { title })
            : (info?.error ?? t("external.notRunningHint"))
      }
      action={
        <div className="mod-disabled__actions">
          {(canStart || reason !== null) && (
            <Button variant="primary" loading={busy} onClick={restart}>
              {reason !== null ? t("external.reenable") : t("external.start")}
            </Button>
          )}
          <Button variant="ghost" onClick={() => useSettingsStore.getState().openSettings("modules")}>
            {t("disabled.openSettings")}
          </Button>
        </div>
      }
    />
  );
}

/** Placeholder of an external module whose backend is starting (its page opens once it runs). */
function ExternalStarting({ moduleId, title }: { moduleId: string; title?: string }) {
  const { t } = useT("modules");
  const info = useModulesStore((s) => s.modules.find((m) => m.id === moduleId));
  return (
    <EmptyState
      className="mod-disabled"
      icon={<Hourglass size={28} />}
      title={t("external.startingTitle", { name: moduleName(moduleId, info) })}
      description={title ? t("external.startingBody", { title }) : t("external.startingHint")}
    />
  );
}

/**
 * Gate of an external module's UI: the skeleton until the module list is
 * known, «not installed» when it is gone, the disabled placeholder when it is
 * off, «starting…» while its backend starts, a start / re-enable prompt while
 * it is not running, else the page.
 */
export function ExternalModuleGate({ moduleId, title, children }: { moduleId: string; title?: string; children: ReactNode }) {
  const { t } = useT("modules");
  const settled = useModulesStore((s) => modulesSettled(s));
  const info = useModulesStore((s) => s.modules.find((m) => m.id === moduleId));
  useModulesStore((s) => s.installed[moduleId]);
  if (!settled) return <PanelSkeleton {...(title ? { title } : {})} />;
  if (!info) {
    return <EmptyState className="mod-disabled" icon={<PackageX size={28} />} title={t("external.notInstalledTitle")} description={t("external.notInstalledBody", { id: moduleId })} />;
  }
  if (!info.enabled) return <ModuleDisabledPlaceholder module={moduleId} {...(title ? { title } : {})} />;
  if (info.state === "starting" && quarantineReason(info) === null) return <ExternalStarting moduleId={moduleId} {...(title ? { title } : {})} />;
  if (!isExternalActive(info)) return <ExternalNotRunning moduleId={moduleId} {...(title ? { title } : {})} />;
  return <>{children}</>;
}

/** A registry panel behind its module gate, loaded lazily. */
export function PanelBody({ def, projectId }: { def: PanelDefinition; projectId: string | null }) {
  const Component = def.component;
  const body = (
    <Suspense fallback={<PanelSkeleton title={def.title} />}>
      <Component projectId={projectId} />
    </Suspense>
  );
  if (def.external) {
    return (
      <ExternalModuleGate moduleId={def.external.moduleId} title={def.title}>
        {body}
      </ExternalModuleGate>
    );
  }
  return (
    <ModuleGate module={def.module} title={def.title}>
      {body}
    </ModuleGate>
  );
}

/**
 * Body of a docked panel whose definition is unknown: an external module
 * panel while the module list loads (skeleton) or after the module was
 * removed; otherwise a plain "unknown panel".
 */
export function UnknownPanelBody({ panelId, external }: { panelId: string; external: boolean }) {
  const { t } = useT(["modules", "shell"]);
  const settled = useModulesStore((s) => modulesSettled(s));
  if (external && !settled) return <PanelSkeleton />;
  if (external) return <EmptyState className="mod-disabled" icon={<PackageX size={28} />} title={t("modules:external.notInstalledTitle")} description={t("modules:external.panelGone")} />;
  return <EmptyState title={t("shell:workspace.unknownPanel")} description={panelId} />;
}
