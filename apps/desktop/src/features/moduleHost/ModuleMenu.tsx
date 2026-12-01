/**
 * "Modules" menu in the title bar: menu items contributed by running
 * external modules (`contributes.menus` with location tools / view / help),
 * grouped by location. Hidden while no module contributes one. Panel context
 * items (`panelContext`) go to the dock tab's context menu instead.
 */
import "../workbench/workbench.css";
import "./moduleHost.css";

import { clsx } from "clsx";
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";

import { useLanguage, useT } from "../../i18n";
import { useModulesVersion } from "../../modules/store";
import { MODULE_FALLBACK_ICON } from "./icons";
import { type ExternalMenuItem, externalMenuItems, runExternalCommand } from "./registry";

const LOCATIONS = ["tools", "view", "help"] as const;

/** Menu items by location (tools, view, help), empty groups dropped. */
export function menuGroups(items: readonly ExternalMenuItem[]): Array<{ location: (typeof LOCATIONS)[number]; items: ExternalMenuItem[] }> {
  return LOCATIONS.map((location) => ({ location, items: items.filter((i) => i.location === location) })).filter((g) => g.items.length > 0);
}

export function ModuleMenu() {
  const { t } = useT("moduleHost");
  const version = useModulesVersion();
  const language = useLanguage();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const groups = useMemo(() => menuGroups(externalMenuItems()), [version, language]);

  useEffect(() => {
    if (!open) return undefined;
    const id = requestAnimationFrame(() => menuRef.current?.querySelector<HTMLElement>("[role='menuitem']")?.focus());
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => {
      cancelAnimationFrame(id);
      window.removeEventListener("mousedown", onDown);
    };
  }, [open]);

  if (groups.length === 0) return null;

  const close = (refocus: boolean) => {
    setOpen(false);
    if (refocus) triggerRef.current?.focus();
  };

  const onMenuKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const items = [...(menuRef.current?.querySelectorAll<HTMLElement>("[role='menuitem']") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    let next: HTMLElement | undefined;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(true);
      return;
    }
    if (e.key === "Tab") {
      close(false);
      return;
    }
    if (e.key === "ArrowDown") next = items[(i + 1) % items.length];
    else if (e.key === "ArrowUp") next = items[(i - 1 + items.length) % items.length];
    else if (e.key === "Home") next = items[0];
    else if (e.key === "End") next = items[items.length - 1];
    if (next) {
      e.preventDefault();
      next.focus();
    }
  };

  const Icon = MODULE_FALLBACK_ICON;
  return (
    <div className="wb-menubar" role="menubar" aria-label={t("menu.aria")} ref={rootRef}>
      <button
        ref={triggerRef}
        type="button"
        role="menuitem"
        className={clsx("wb-menubar__btn", open && "wb-menubar__btn--open")}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        {t("menu.title")}
      </button>
      {open && (
        <div className="wb-menu" role="menu" aria-label={t("menu.aria")} ref={menuRef} onKeyDown={onMenuKey}>
          {groups.map((g, gi) => (
            <div key={g.location} role="group" aria-label={t(`menu.location.${g.location}`)}>
              {gi > 0 && <div className="wb-menu__sep" role="separator" />}
              <div className="wb-menu__label" aria-hidden="true">
                {t(`menu.location.${g.location}`)}
              </div>
              {g.items.map((item) => (
                <button
                  key={`${g.location}:${item.command}`}
                  type="button"
                  role="menuitem"
                  tabIndex={-1}
                  className="wb-menu__item"
                  onClick={() => {
                    close(false);
                    void runExternalCommand(item.command).catch(() => undefined);
                  }}
                >
                  <Icon size={14} className="wb-menu__icon" />
                  <span className="wb-menu__text">{item.title}</span>
                  <span className="wb-menu__meta">{item.moduleName}</span>
                </button>
              ))}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
