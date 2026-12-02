import type { ThemeConfig, VsCodeExtensionCommands } from "@orkestr/protocol";
import { BUILTIN_THEME_ORDER, BUILTIN_THEMES, Kbd, Spinner } from "@orkestr/ui";
import { clsx } from "clsx";
import {
  Clock,
  CornerDownLeft,
  FolderOpen,
  Palette,
  PanelsTopLeft,
  Search,
  ShieldAlert,
  TerminalSquare,
  type LucideIcon,
} from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { openProject } from "../core/client";
import { chordSteps } from "../features/commands/keys";
import { type AppCommand, availableCommands } from "../features/commands/registry";
import { fuzzyMatch, highlightSegments } from "../features/search/fuzzy";
import { t, useAllLanguages, useLanguage, useT } from "../i18n";
import { SEARCH_PREFIX, usePaletteStore } from "../features/search/paletteStore";
import "../features/search/palette.css";
import { projectsProvider, searchAll, type SearchGroup, type SearchResult } from "../features/search/providers";
import { useModulesVersion } from "../modules/store";
import { availablePanels } from "../panels/registry";
import { useThemeStore } from "../features/theme/themeStore";
import { commandLabel, flattenCommands, useLauncherStore, vscodePaletteQuery } from "../features/vscode/launcher";
import { useAppStore } from "../store/app";
import { workspaceActions } from "./workspaceActions";
import { Overlay } from "./Overlay";

export { fuzzyScore } from "../features/search/fuzzy";

/** A runnable palette entry (registry command, panel, theme or search result). */
export interface PaletteItem {
  id: string;
  title: string;
  group: string;
  icon?: LucideIcon;
  hint?: string;
  shortcut?: string;
  subtitle?: string;
  keywords?: string;
  disabled?: boolean;
  indices: number[];
  run: () => void | Promise<void>;
}

/** Dynamic entries derived from registries (panels, layout, themes). */
function builtinItems(themes: readonly ThemeConfig[], selectTheme: (id: string) => void): PaletteItem[] {
  const list: PaletteItem[] = [];
  // Panels of disabled modules are not offered (modules/catalog.ts).
  for (const panel of availablePanels()) {
    list.push({
      id: `panel.open.${panel.id}`,
      title: t("shell:palette.openPanel", { title: panel.title }),
      group: t("shell:palette.groups.panels"),
      icon: panel.icon,
      hint: panel.phase > 0 ? t("common:phase", { phase: panel.phase }) : undefined,
      // Both languages stay searchable: the English id plus the localized description.
      keywords: `${panel.id} ${panel.description}`,
      indices: [],
      run: () => workspaceActions.openPanel(panel.id),
    });
  }
  // "Reset layout" comes from the layout feature's registry command (`layout.reset`).
  for (const theme of themes) {
    list.push({
      id: `theme.${theme.id}`,
      title: t("shell:palette.theme", { name: theme.name }),
      group: t("shell:palette.groups.appearance"),
      icon: Palette,
      keywords: `theme тема ${theme.mode} ${t(`shell:palette.themeModes.${theme.mode}`)}`,
      indices: [],
      run: () => selectTheme(theme.id),
    });
  }
  return list;
}

function fromCommand(c: AppCommand, projectId: string | null): PaletteItem {
  const item: PaletteItem = {
    id: c.id,
    title: c.title,
    group: c.group,
    keywords: c.keywords?.join(" "),
    disabled: c.enabled ? !c.enabled({ projectId }) : false,
    indices: [],
    run: () => c.run({ projectId }),
  };
  if (c.icon) item.icon = c.icon;
  if (c.shortcut) item.shortcut = c.shortcut;
  return item;
}

/**
 * Drops later items whose id is already taken: ids are React keys and DOM ids
 * (`aria-activedescendant`), so a duplicate would break both. Registry
 * commands come first and win.
 */
export function uniqueById<T extends { id: string }>(items: T[]): T[] {
  const seen = new Set<string>();
  return items.filter((item) => {
    if (seen.has(item.id)) return false;
    seen.add(item.id);
    return true;
  });
}

/** Ranks `items` for `query`; empty query keeps registry order. */
export function rankItems(items: readonly PaletteItem[], query: string): PaletteItem[] {
  if (!query.trim()) return [...items];
  const scored: Array<{ item: PaletteItem; score: number }> = [];
  for (const item of items) {
    const byTitle = fuzzyMatch(query, item.title);
    const byExtra = fuzzyMatch(query, `${item.group} ${item.keywords ?? ""}`);
    if (!byTitle && !byExtra) continue;
    const score = byTitle ? byTitle.score : (byExtra?.score ?? 0) - 200;
    scored.push({ item: { ...item, indices: byTitle?.indices ?? [] }, score: item.disabled ? score - 500 : score });
  }
  return scored.sort((a, b) => b.score - a.score).map((x) => x.item);
}

/** The order rows are displayed in (grouped); selection indices refer to it. */
export function displayOrder(items: readonly PaletteItem[]): PaletteItem[] {
  return groupItems(items).flatMap((g) => g.items);
}

/** Groups items keeping first-appearance order of groups. */
export function groupItems(items: readonly PaletteItem[]): Array<{ group: string; items: PaletteItem[] }> {
  const groups = new Map<string, PaletteItem[]>();
  for (const it of items) {
    const g = groups.get(it.group);
    if (g) g.push(it);
    else groups.set(it.group, [it]);
  }
  return [...groups].map(([group, list]) => ({ group, items: list }));
}

function Highlight({ text, indices }: { text: string; indices: number[] }) {
  return (
    <>
      {highlightSegments(text, indices).map((s, i) =>
        s.match ? (
          <mark key={i} className="palette__mark">
            {s.text}
          </mark>
        ) : (
          <span key={i}>{s.text}</span>
        ),
      )}
    </>
  );
}

function Shortcut({ keys }: { keys: string }) {
  // Chords (`Ctrl+K Ctrl+O`) show each step as its own key group.
  return (
    <span className="palette__shortcut">
      {chordSteps(keys).map((step, i) => (
        <span key={i} className="palette__chord">
          {step.split("+").map((k, j) => (
            <Kbd key={j}>{k}</Kbd>
          ))}
        </span>
      ))}
    </span>
  );
}

/** Ctrl+K command palette (§54) with fuzzy search, recents and `/` global search. */
export function CommandPalette() {
  const open = useAppStore((s) => s.paletteOpen);
  const setOpen = useAppStore((s) => s.setPaletteOpen);
  const libraryThemes = useThemeStore((s) => s.themes);
  // Built-ins are listed even before the library loads (offline / not connected yet).
  const themes = useMemo(
    () => (libraryThemes.length > 0 ? libraryThemes.map((e) => e.theme) : BUILTIN_THEME_ORDER.flatMap((id) => BUILTIN_THEMES[id] ?? [])),
    [libraryThemes],
  );
  const projectId = useAppStore((s) => s.activeProjectId);
  const projectsVersion = useAppStore((s) => s.projects);
  const initialQuery = usePaletteStore((s) => s.initialQuery);
  const recent = usePaletteStore((s) => s.recent);
  const noteRecent = usePaletteStore((s) => s.noteRecent);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [searchGroups, setSearchGroups] = useState<SearchGroup[]>([]);
  const [searching, setSearching] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const { t: ts } = useT(["shell", "common"]);
  const language = useLanguage();
  // "Switch Language / Сменить язык" names the target in its own language.
  const allLanguages = useAllLanguages(open);
  const modulesVersion = useModulesVersion();
  const recentGroup = ts("shell:palette.groups.recent");

  useEffect(() => {
    if (open) {
      setQuery(initialQuery);
      setIndex(0);
      usePaletteStore.setState({ initialQuery: "" });
      requestAnimationFrame(() => inputRef.current?.focus());
    }
    // Only when the palette opens.
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  const searchMode = query.startsWith(SEARCH_PREFIX);
  const searchQuery = searchMode ? query.slice(SEARCH_PREFIX.length) : "";
  // `VS Code:` lists the commands of the extensions installed in VS Code.
  const vscodeQuery = searchMode ? null : vscodePaletteQuery(query);
  const vscodeMode = vscodeQuery !== null;
  const vscodeExtensions = useLauncherStore((s) => s.extensions);
  const vscodeLoading = useLauncherStore((s) => s.loading);
  useEffect(() => {
    if (open && vscodeMode) void useLauncherStore.getState().load();
  }, [open, vscodeMode]);
  const vscodeItems = useMemo<PaletteItem[]>(
    () => (vscodeMode ? vscodeCommandItems(vscodeExtensions ?? []) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [vscodeMode, vscodeExtensions, language],
  );

  // Global search mode: run providers (debounced, abortable).
  useEffect(() => {
    if (!open || !searchMode) return;
    const ctrl = new AbortController();
    setSearching(true);
    const t = setTimeout(() => {
      const q = searchQuery.trim();
      // With an empty query list every project (most recent first) so `/` alone is useful.
      const run = q ? searchAll(q, ctrl.signal) : Promise.resolve(allProjectsGroup());
      run.then(
        (groups) => {
          if (!ctrl.signal.aborted) {
            setSearchGroups(groups);
            setSearching(false);
          }
        },
        () => !ctrl.signal.aborted && setSearching(false),
      );
    }, 80);
    return () => {
      ctrl.abort();
      clearTimeout(t);
    };
  }, [open, searchMode, searchQuery, projectsVersion]);

  const allItems = useMemo<PaletteItem[]>(
    () =>
      uniqueById([
        ...availableCommands().map((c) => fromCommand(c, projectId)),
        ...builtinItems(themes, (id) => void useThemeStore.getState().selectTheme(id)),
      ]),
    // `open`: `enabled()` and dynamic titles are evaluated each time the palette
    // opens — memoized once, a command disabled at startup (voice config not
    // loaded yet) stayed disabled and Enter silently did nothing.
    // `language`: titles and groups are re-read when the UI language changes.
    // `modulesVersion`: commands and panels of disabled modules are hidden.
    // `allLanguages`: bilingual titles once the other language is loaded.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [open, projectId, themes, language, modulesVersion, allLanguages],
  );

  const results = useMemo<PaletteItem[]>(() => {
    if (searchMode) {
      return searchGroups.flatMap((g) =>
        g.results.map((r) => {
          const item: PaletteItem = {
            id: r.id,
            title: r.title,
            group: g.provider.title,
            indices: r.indices,
            run: r.run,
          };
          if (r.icon) item.icon = r.icon;
          if (r.subtitle) item.subtitle = r.subtitle;
          return item;
        }),
      );
    }
    if (vscodeQuery !== null) return rankItems(vscodeItems, vscodeQuery);
    if (!query.trim()) {
      const byId = new Map(allItems.map((i) => [i.id, i]));
      const recentItems = recent
        .map((id) => byId.get(id))
        .filter((i): i is PaletteItem => i !== undefined)
        .map((i) => ({ ...i, group: recentGroup }));
      const recentIds = new Set(recentItems.map((i) => i.id));
      return [...recentItems, ...allItems.filter((i) => !recentIds.has(i.id))];
    }
    return rankItems(allItems, query);
  }, [searchMode, searchGroups, query, allItems, recent, recentGroup, vscodeQuery, vscodeItems]);

  // Rows are displayed grouped; keyboard selection and Enter must address
  // the same (display) order, not the ranking order.
  const ordered = useMemo(() => displayOrder(results), [results]);

  useEffect(() => {
    setIndex((i) => Math.min(i, Math.max(0, results.length - 1)));
  }, [results.length]);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }, [index]);

  if (!open) return null;

  const run = (item: PaletteItem | undefined) => {
    if (!item || item.disabled) return;
    setOpen(false);
    if (!searchMode && !vscodeMode) noteRecent(item.id);
    Promise.resolve(item.run()).catch((e: unknown) => console.error(`command ${item.id} failed`, e));
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setIndex((i) => (ordered.length ? (i + 1) % ordered.length : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setIndex((i) => (ordered.length ? (i - 1 + ordered.length) % ordered.length : 0));
    } else if (e.key === "Home" && e.ctrlKey) {
      e.preventDefault();
      setIndex(0);
    } else if (e.key === "End" && e.ctrlKey) {
      e.preventDefault();
      setIndex(Math.max(0, ordered.length - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(ordered[index]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      setOpen(false);
    } else if (e.key === "Backspace" && query === SEARCH_PREFIX) {
      // Leave search mode with one backspace.
      e.preventDefault();
      setQuery("");
    }
  };

  let flatIndex = -1;
  const empty: ReactNode = searchMode ? (
    searching ? (
      <>
        <Spinner size={14} /> {ts("shell:palette.searching")}
      </>
    ) : searchQuery.trim() ? (
      <>
        <Search size={18} /> {ts("shell:palette.nothingFound", { query: searchQuery.trim() })}
      </>
    ) : (
      <>
        <PanelsTopLeft size={18} /> {ts("shell:palette.noProjects")}
      </>
    )
  ) : vscodeMode && vscodeLoading ? (
    <>
      <Spinner size={14} /> {t("vscodeLauncher:loading")}
    </>
  ) : (
    <>
      <PanelsTopLeft size={18} /> {ts("shell:palette.noCommands")}
    </>
  );

  return (
    <Overlay className="overlay--top" onDismiss={() => setOpen(false)}>
      <div className="palette" role="dialog" aria-modal="true" aria-label={ts("shell:palette.label")} onKeyDown={onKeyDown}>
        <div className="palette__search">
          {searchMode ? <span className="palette__mode">{ts("shell:palette.searchMode")}</span> : <Search size={16} />}
          <input
            ref={inputRef}
            className="palette__input"
            placeholder={searchMode ? ts("shell:palette.searchPlaceholder") : ts("shell:palette.placeholder")}
            value={searchMode ? searchQuery : query}
            onChange={(e) => {
              setQuery(searchMode ? SEARCH_PREFIX + e.target.value : e.target.value);
              setIndex(0);
            }}
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-autocomplete="list"
            aria-activedescendant={ordered[index] ? `palette-${ordered[index]?.id}` : undefined}
          />
          {searching && <Spinner size={14} />}
          <Kbd>Esc</Kbd>
        </div>
        <div className="palette__list" id="palette-list" role="listbox" ref={listRef} aria-label={ts("shell:palette.results")}>
          {results.length === 0 && <div className="palette__empty">{empty}</div>}
          {groupItems(results).map(({ group, items }) => (
            <div key={group} role="group" aria-label={group}>
              <div className="palette__group" aria-hidden="true">
                {group === recentGroup && <Clock size={10} />} {group}
              </div>
              {items.map((item) => {
                flatIndex += 1;
                const i = flatIndex;
                const Icon = item.icon;
                return (
                  <div
                    key={`${group}-${item.id}`}
                    id={`palette-${item.id}`}
                    role="option"
                    aria-selected={i === index}
                    aria-disabled={item.disabled || undefined}
                    data-index={i}
                    className={clsx(
                      "palette__item",
                      i === index && "palette__item--active",
                      item.disabled && "palette__item--disabled",
                    )}
                    onMouseMove={() => setIndex(i)}
                    onClick={() => run(item)}
                  >
                    <span className="palette__icon">{Icon ? <Icon size={16} /> : <CornerDownLeft size={14} />}</span>
                    <span className="palette__title">
                      <Highlight text={item.title} indices={item.indices} />
                      {item.subtitle && <span className="palette__subtitle">{item.subtitle}</span>}
                    </span>
                    {item.hint && <span className="palette__hint">{item.hint}</span>}
                    {item.shortcut && <Shortcut keys={item.shortcut} />}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
        <div className="palette__footer">
          <span>
            <Kbd>↑</Kbd>
            <Kbd>↓</Kbd> {ts("shell:palette.navigate")}
          </span>
          <span>
            <Kbd>Enter</Kbd> {ts("shell:palette.run")}
          </span>
          <span>
            <Kbd>/</Kbd> {ts("shell:palette.searchProjects")}
          </span>
          <span className="palette__footer-panels">{searchMode ? ts("shell:palette.globalSearch") : ts("shell:palette.commandCount", { count: allItems.length })}</span>
        </div>
      </div>
    </Overlay>
  );
}

/** Palette rows for every VS Code extension command (`VS Code:` prefix). */
export function vscodeCommandItems(extensions: readonly VsCodeExtensionCommands[]): PaletteItem[] {
  return flattenCommands(extensions).map(({ ext, cmd }) => {
    const item: PaletteItem = {
      id: `vscode-cmd:${cmd.id}`,
      title: commandLabel(cmd),
      group: t("vscodeLauncher:palette.group", { name: ext.displayName }),
      icon: cmd.dangerous ? ShieldAlert : TerminalSquare,
      subtitle: cmd.id,
      keywords: `${ext.displayName} ${ext.id} ${cmd.id}`,
      indices: [],
      run: () => void useLauncherStore.getState().launch({ kind: "command", commandId: cmd.id, title: cmd.title }),
    };
    if (cmd.keybinding) item.hint = cmd.keybinding;
    return item;
  });
}

/** `/` with an empty query: every project, most recently opened first. */
function allProjectsGroup(): SearchGroup[] {
  const { projects } = useAppStore.getState();
  if (projects.length === 0) return [];
  const sorted = [...projects].sort((a, b) => (b.lastOpenedAt ?? "").localeCompare(a.lastOpenedAt ?? ""));
  return [
    {
      provider: projectsProvider,
      results: sorted.map((p) => {
        const r: SearchResult = {
          id: `project:${p.id}`,
          title: p.name,
          icon: FolderOpen,
          score: 0,
          indices: [],
          run: () => openProject(p.id),
        };
        if (p.rootPath) r.subtitle = p.rootPath;
        return r;
      }),
    },
  ];
}
