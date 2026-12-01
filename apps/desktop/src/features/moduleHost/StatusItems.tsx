/**
 * Status bar items of running external modules (`contributes.statusBar`).
 * An item with a command runs it on click (opens the module's panel or calls
 * its backend); the others are plain text.
 */
import "./moduleHost.css";

import { useMemo } from "react";

import { useLanguage } from "../../i18n";
import { useModulesVersion } from "../../modules/store";
import { externalStatusBarItems, runExternalCommand } from "./registry";

export function ModuleStatusItems({ alignment }: { alignment: "left" | "right" }) {
  const version = useModulesVersion();
  const language = useLanguage();
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const items = useMemo(() => externalStatusBarItems().filter((i) => i.alignment === alignment), [version, language, alignment]);
  if (items.length === 0) return null;
  return (
    <>
      {items.map((item) => {
        const title = item.tooltip ?? undefined;
        if (!item.command) {
          return (
            <div key={item.id} className="statusbar__item statusbar__item--muted" title={title} data-module-status={item.moduleId}>
              <span>{item.text}</span>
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
            <span>{item.text}</span>
          </button>
        );
      })}
    </>
  );
}
