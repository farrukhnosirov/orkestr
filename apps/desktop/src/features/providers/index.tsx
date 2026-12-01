/**
 * Provider hub UI (§55): "AI Providers" and "AI Manager" settings sections,
 * palette commands. The reusable <ProviderSetup/> (onboarding embeds it) lives in `./ProviderSetup`.
 */
import { ListOrdered, Plug, Sparkles } from "lucide-react";

import { t } from "../../i18n";
import type { AppCommand } from "../commands/registry";
import { lazySection } from "../settings/lazySection";
import type { SettingsSection } from "../settings/sections";
import { useSettingsStore } from "../settings/settingsStore";
import { checkHealth, loadProviders, useProvidersStore } from "./store";

// `ManagerSettings` / `ProviderSetup` are imported from their own files (they
// stay out of the startup chunk; section bodies load on first show).
export { ModelPicker } from "./ModelPicker";
export { useProvidersLive, useProvidersStore } from "./store";
export { instanceName } from "./logic";

export const providersSettingsSection: SettingsSection = {
  id: "providers",
  get title() {
    return t("providers:sections.providers");
  },
  icon: Plug,
  order: 20,
  component: lazySection(() => import("./ProvidersSection").then((m) => m.ProvidersSection)),
};

export const managerSettingsSection: SettingsSection = {
  id: "manager",
  get title() {
    return t("providers:sections.manager");
  },
  icon: Sparkles,
  order: 21,
  component: lazySection(() => import("./ProvidersSection").then((m) => m.ManagerSection)),
};

/** «Приоритет ИИ-источников» (ADR-0051). */
export const sourcesSettingsSection: SettingsSection = {
  id: "sources",
  get title() {
    return t("providers:sections.sources");
  },
  icon: ListOrdered,
  order: 22,
  component: lazySection(() => import("./SourcePriority").then((m) => m.SourcePrioritySettings)),
};

function openSettings(section: string): void {
  useSettingsStore.getState().openSettings(section);
}

export const providerCommands: AppCommand[] = [
  {
    id: "providers.open",
    get title() {
      return t("providers:commands.open");
    },
    get group() {
      return t("providers:commands.group");
    },
    icon: Plug,
    keywords: ["provider", "api key", "openai", "anthropic", "claude", "codex", "gemini", "ollama", "deepseek", "провайдер", "ключ", "подключить"],
    run: () => openSettings("providers"),
  },
  {
    id: "providers.manager",
    get title() {
      return t("providers:commands.manager");
    },
    get group() {
      return t("providers:commands.group");
    },
    icon: Sparkles,
    keywords: ["manager", "model", "routing", "fallback", "менеджер", "модель", "маршрутизация", "резервная"],
    run: () => openSettings("manager"),
  },
  {
    id: "providers.checkAll",
    get title() {
      return t("providers:commands.checkAll");
    },
    get group() {
      return t("providers:commands.group");
    },
    icon: Plug,
    keywords: ["health", "status", "test", "проверить", "доступность", "провайдеры"],
    run: async () => {
      if (!useProvidersStore.getState().loaded) await loadProviders();
      await Promise.allSettled(
        useProvidersStore
          .getState()
          .providers.filter((p) => p.provider.enabled)
          .map((p) => checkHealth(p.provider.id)),
      );
    },
  },
];
