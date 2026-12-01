/**
 * Pages of external modules (loaded on demand): a panel or a settings
 * section in the module's sandboxed iframe ({@link ModuleFrame}). The
 * manifest is read live from the module store, so an update of the module
 * reloads its page.
 */
import { useModulesStore } from "../../modules/store";
import { installedManifest } from "../../modules/external";
import { useT } from "../../i18n";
import { ModuleFrame } from "./ModuleFrame";

function useManifest(moduleId: string) {
  return useModulesStore((s) => installedManifest(moduleId, s));
}

function Missing({ moduleId }: { moduleId: string }) {
  const { t } = useT("moduleHost");
  return (
    <div className="mc-error" role="alert">
      {t("frame.notInstalled", { module: moduleId })}
    </div>
  );
}

export function ExternalPanelView({ moduleId, viewId }: { moduleId: string; viewId: string }) {
  const manifest = useManifest(moduleId);
  if (!manifest) return <Missing moduleId={moduleId} />;
  return (
    <div className="module-frame-host" style={{ width: "100%", height: "100%" }}>
      <ModuleFrame key={`${manifest.id}@${manifest.version}`} manifest={manifest} view={{ kind: "panel", id: viewId }} />
    </div>
  );
}

export function ExternalSettingsView({ moduleId, viewId }: { moduleId: string; viewId: string }) {
  const manifest = useManifest(moduleId);
  if (!manifest) return <Missing moduleId={moduleId} />;
  return (
    <div className="module-frame-host module-frame-host--settings" style={{ width: "100%", minHeight: 420, height: "60vh" }}>
      <ModuleFrame key={`${manifest.id}@${manifest.version}`} manifest={manifest} view={{ kind: "settings", id: viewId }} />
    </div>
  );
}
