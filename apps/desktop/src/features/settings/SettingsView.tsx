import { IconButton } from "@orkestr/ui";
import { clsx } from "clsx";
import { Settings2, X } from "lucide-react";
import { type KeyboardEvent, Suspense, useEffect, useMemo, useRef } from "react";

import { isOverlayKeyEvent } from "../../components/Overlay";
import { useT } from "../../i18n";
import { useAppStore } from "../../store/app";
import { PanelSkeleton } from "../../modules/ModuleGate";
import { useModulesVersion } from "../../modules/store";
import { visibleSections } from "./sections";
import { useSettingsStore } from "./settingsStore";
import "./settings.css";

/** Full-screen Settings overlay (TitleBar gear, `Ctrl+,`, command "Open Settings"). */
export function SettingsView() {
  const open = useSettingsStore((s) => s.open);
  const sectionId = useSettingsStore((s) => s.section);
  const setSection = useSettingsStore((s) => s.setSection);
  const close = useSettingsStore((s) => s.closeSettings);
  const projectId = useAppStore((s) => s.activeProjectId);
  // Sections of disabled modules are hidden (re-read when modules change).
  const modulesVersion = useModulesVersion();
  const sections = useMemo(() => visibleSections(), [modulesVersion]); // eslint-disable-line react-hooks/exhaustive-deps
  // Re-renders on language change; section titles are localized getters.
  const { t } = useT("shell");
  const navRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const restoreFocus = useRef<HTMLElement | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);

  const current = sections.find((s) => s.id === sectionId) ?? sections[0];

  useEffect(() => {
    if (!open) return;
    restoreFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const idx = Math.max(0, sections.findIndex((s) => s.id === current?.id));
    requestAnimationFrame(() => navRefs.current[idx]?.focus());
    if (!useSettingsStore.getState().settings) void useSettingsStore.getState().load();
    // Escape also works when the focus fell out of the overlay (a click on
    // empty space leaves it on <body>); a modal dialog on top answers first.
    const onDocKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || isOverlayKeyEvent(e)) return;
      const active = document.activeElement;
      if (active && active !== document.body && !rootRef.current?.contains(active)) return;
      e.preventDefault();
      close();
    };
    document.addEventListener("keydown", onDocKey);
    return () => {
      document.removeEventListener("keydown", onDocKey);
      restoreFocus.current?.focus();
    };
    // Runs only when the overlay opens (section changes must not steal focus).
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!open || !current) return null;

  const onNavKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const pos = sections.findIndex((s) => s.id === current.id);
    let next: number | undefined;
    if (e.key === "ArrowDown") next = (pos + 1) % sections.length;
    else if (e.key === "ArrowUp") next = (pos - 1 + sections.length) % sections.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = sections.length - 1;
    if (next === undefined) return;
    e.preventDefault();
    const s = sections[next];
    if (s) {
      setSection(s.id);
      navRefs.current[next]?.focus();
    }
  };

  const Section = current.component;
  return (
    <div
      ref={rootRef}
      className="settings-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-title"
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <aside className="settings-nav">
        <div className="settings-nav__head" id="settings-title">
          <Settings2 size={16} /> {t("settings.title")}
        </div>
        <div role="tablist" aria-orientation="vertical" aria-label={t("settings.sections")} onKeyDown={onNavKey}>
          {sections.map((s, i) => {
            const Icon = s.icon;
            const active = s.id === current.id;
            return (
              <button
                key={s.id}
                ref={(el) => {
                  navRefs.current[i] = el;
                }}
                type="button"
                role="tab"
                id={`settings-tab-${s.id}`}
                aria-selected={active}
                aria-controls="settings-panel"
                tabIndex={active ? 0 : -1}
                className={clsx("settings-nav__item", active && "settings-nav__item--active")}
                onClick={() => setSection(s.id)}
              >
                <Icon size={15} />
                {s.title}
              </button>
            );
          })}
        </div>
      </aside>
      <main className="settings-main">
        <header className="settings-main__head">
          <h2 className="settings-main__title">{current.title}</h2>
          <IconButton label={t("settings.close")} icon={<X size={16} />} onClick={close} tooltip="left" />
        </header>
        <div
          className="settings-main__body"
          role="tabpanel"
          id="settings-panel"
          aria-labelledby={`settings-tab-${current.id}`}
        >
          {/* Sections of optional modules may load lazily. */}
          <Suspense fallback={<PanelSkeleton title={current.title} />}>
            <Section projectId={projectId} />
          </Suspense>
        </div>
      </main>
    </div>
  );
}
