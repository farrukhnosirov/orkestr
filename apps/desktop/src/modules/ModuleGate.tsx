/**
 * Module-aware panel body: a panel of a disabled module renders a "Module
 * disabled" placeholder (with "Enable") instead of its code; an enabled one
 * loads lazily behind a themed skeleton. While the module state is still
 * unknown, module panels wait on the skeleton so a disabled module's code
 * never runs.
 */
import { Button, EmptyState, Skeleton, SkeletonLines } from "@orkestr/ui";
import { PlugZap } from "lucide-react";
import { type ReactNode, Suspense, useState } from "react";

import { useT } from "../i18n";
import { useSettingsStore } from "../features/settings/settingsStore";
import type { PanelDefinition } from "../panels/types";
import { enableModule } from "./actions";
import type { BuiltinModuleId } from "./catalog";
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

/** A registry panel behind its module gate, loaded lazily. */
export function PanelBody({ def, projectId }: { def: PanelDefinition; projectId: string | null }) {
  const Component = def.component;
  return (
    <ModuleGate module={def.module} title={def.title}>
      <Suspense fallback={<PanelSkeleton title={def.title} />}>
        <Component projectId={projectId} />
      </Suspense>
    </ModuleGate>
  );
}
