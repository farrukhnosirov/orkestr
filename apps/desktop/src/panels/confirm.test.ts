// @vitest-environment node
/**
 * Guard: confirmations use the themed `useConfirm()` dialog (focus trap,
 * Escape, the app theme), never the native `window.confirm` / `alert` /
 * `prompt`, which ignore the theme and block the webview.
 */
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const SRC = fileURLToPath(new URL("..", import.meta.url));
const NATIVE = /\b(?:window|globalThis|self)\s*\.\s*(?:confirm|alert|prompt)\s*\(/;

function sources(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    if (statSync(full).isDirectory()) {
      if (name === "locales" || name === "node_modules") continue;
      out.push(...sources(full));
    } else if (/\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name)) {
      out.push(full);
    }
  }
  return out;
}

describe("native dialogs", () => {
  it("no source file calls window.confirm / alert / prompt", () => {
    const offenders: string[] = [];
    for (const file of sources(SRC)) {
      readFileSync(file, "utf8")
        .split("\n")
        .forEach((line, i) => {
          const code = line.replace(/\/\/.*$/, "").replace(/^\s*\*.*$/, "");
          if (NATIVE.test(code)) offenders.push(`${relative(SRC, file).split(sep).join("/")}:${i + 1}`);
        });
    }
    expect(offenders).toEqual([]);
  });
});
