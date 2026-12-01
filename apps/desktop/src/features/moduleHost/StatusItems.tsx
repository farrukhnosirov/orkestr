/**
 * Status bar items of running external modules (`contributes.statusBar`).
 * An item with a command runs it on click (opens the module's panel or calls
 * its backend); the others are plain text. A module backend may change an
 * item's text / tooltip on the fly (`modules.statusItem` → `ModuleStatusItem`,
 * kept in the module store until the module stops running).
 */
import "./moduleHost.css";

import { localized } from "@orkestr/module-sdk";
import { useMemo } from "react";

import { useLanguage } from "../../i18n";
import { type StatusItemOverride, statusItemKey, useModulesStore, useModulesVersion } from "../../modules/store";
import { parseContributionId, type ModuleStatusBarDef } from "./contributions";
import { externalStatusBarItems, runExternalCommand } from "./registry";

/** Text and tooltip of an item with the backend's live override applied. */
export function statusItemTexts(
  item: Pick<ModuleStatusBarDef, "id" | "moduleId" | "text" | "tooltip">,
  overrides: Readonly<Record<string, StatusItemOverride>>,
  language: string,
): { text: string; tooltip: string | undefined } {
  const itemId = parseContributionId(item.id)?.id ?? item.id;
  const o = overrides[statusItemKey(item.moduleId, itemId)];
  const text = o?.text !== undefined ? localized(o.text, language) : item.text;
  const tooltip = o?.tooltip !== undefined ? localized(o.tooltip, language) : (item.tooltip ?? "");
  return { text, tooltip: tooltip === "" ? undefined : tooltip };
}

export function ModuleStatusItems({ alignment }: { alignment: "left" | "right" }) {
  const version = useModulesVersion();
  const language = useLanguage();
  const overrides = useModulesStore((s) => s.statusItems);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const items = useMemo(() => externalStatusBarItems().filter((i) => i.alignment === alignment), [version, language, alignment]);
  if (items.length === 0) return null;
  return (
    <>
      {items.map((item) => {
        const { text, tooltip: title } = statusItemTexts(item, overrides, language);
        if (!item.command) {
          return (
            <div key={item.id} className="statusbar__item statusbar__item--muted" title={title} data-module-status={item.moduleId}>
              <span>{text}</span>
            </div>
          );
        }
        const command = item.command;
        return (
          <button
            key={item.id}
            type="button"
            className="statusbar__item statusbar__item--button"
            title={title}
            data-module-status={item.moduleId}
            onClick={() => void runExternalCommand(command).catch(() => undefined)}
          >
            <span>{text}</span>
          </button>
        );
      })}
    </>
  );
}
