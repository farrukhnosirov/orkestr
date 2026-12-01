/**
 * Monaco for the Git diffs. Loaded lazily (only when a diff is shown), so
 * Monaco never lands in the initial bundle or in unit tests.
 *
 * Monaco has one global theme for every editor on the page. The Git diffs
 * therefore use the Code panel's bootstrap (`getMonaco()`: workers, the
 * `orkestr-dark` theme with token rules from the live `--ok-*` tokens, or the
 * VS Code theme chosen in Settings → Editor) instead of defining a theme of
 * their own, which would strip the code editor's syntax colors whenever a
 * diff opened.
 */
import * as monaco from "monaco-editor";
import { onThemeApplied } from "@orkestr/ui";

import { editorThemeName } from "../Code/ext/editorExtensions";
import { applyTokensTheme, getMonaco } from "../Code/monaco";

getMonaco();

/** Name of the shared editor theme (the Orkestr or the VS Code one). */
export function themeName(): string {
  return editorThemeName();
}

// Follow theme switches even while the Code panel is not open.
onThemeApplied(() => applyTokensTheme());

export { monaco };
