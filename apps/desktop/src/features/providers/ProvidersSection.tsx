/**
 * Settings → AI Providers / AI Manager section bodies (loaded on first show,
 * see `settings/lazySection.ts`; the entries live in `providers/index.tsx`).
 */
import { useT } from "../../i18n";
import { useModuleEnabled } from "../../modules/store";
import type { SettingsSectionProps } from "../settings/sections";
import { ClaudeEngineCard } from "../claudeEngine/ClaudeEngineCard";
import { CodexEngineCard } from "../engines/CodexEngineCard";
import { EnginesCard } from "../engines/EnginesCard";
import { ManagerSettings } from "./ManagerSettings";
import { ProviderSetup } from "./ProviderSetup";
import { loadProviders } from "./store";

export function ProvidersSection(_props: SettingsSectionProps) {
  const { t: tr } = useT("providers");
  const claudeOn = useModuleEnabled("claudeCode");
  const codexOn = useModuleEnabled("codex");
  return (
    <div className="pv">
      <p className="pv__intro">{tr("intro")}</p>
      {/* Engine cards of optional modules (claudeEngine.* / codex.* + engines.*). */}
      {claudeOn && <ClaudeEngineCard onApplied={() => void loadProviders()} />}
      {codexOn && <CodexEngineCard />}
      {codexOn && <EnginesCard />}
      <ProviderSetup />
    </div>
  );
}

export function ManagerSection(_props: SettingsSectionProps) {
  return <ManagerSettings />;
}
