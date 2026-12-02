#!/usr/bin/env node
// Startup bundle of the desktop app: the entry chunk + every chunk it imports
// statically (the `modulepreload` links Vite writes into dist/index.html) and
// the stylesheets linked from index.html. Prints raw and gzip sizes.
//
//   npm run build -w apps/desktop      (or `npx vite build` in apps/desktop)
//   node scripts/perf/measure-bundle.mjs [--dist apps/desktop/dist] [--top 15] [--json]
//
// Lazy chunks (dynamic `import()`) are not counted: they load on demand.

import { readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const args = process.argv.slice(2);
const opt = (name, def) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : def;
};
const dist = resolve(root, opt("--dist", "apps/desktop/dist"));
const top = Number(opt("--top", "15"));
const html = readFileSync(join(dist, "index.html"), "utf8");

const attr = (tag, name) => new RegExp(`${name}="([^"]+)"`).exec(tag)?.[1] ?? null;
const tags = html.match(/<(script|link)\b[^>]*>/g) ?? [];
const js = new Set();
const css = new Set();
for (const tag of tags) {
  if (tag.startsWith("<script") && /type="module"/.test(tag)) {
    const src = attr(tag, "src");
    if (src) js.add(src);
  } else if (/rel="modulepreload"/.test(tag)) {
    const href = attr(tag, "href");
    if (href) js.add(href);
  } else if (/rel="stylesheet"/.test(tag)) {
    const href = attr(tag, "href");
    if (href) css.add(href);
  }
}

function size(rel) {
  const file = join(dist, rel.replace(/^\//, ""));
  const raw = statSync(file).size;
  const gzip = gzipSync(readFileSync(file), { level: 9 }).length;
  return { file: rel, raw, gzip };
}

const jsFiles = [...js].map(size).sort((a, b) => b.raw - a.raw);
const cssFiles = [...css].map(size).sort((a, b) => b.raw - a.raw);
const sum = (list, key) => list.reduce((n, f) => n + f[key], 0);
const kb = (n) => `${(n / 1024).toFixed(1)} kB`;
const result = {
  js: { files: jsFiles.length, raw: sum(jsFiles, "raw"), gzip: sum(jsFiles, "gzip") },
  css: { files: cssFiles.length, raw: sum(cssFiles, "raw"), gzip: sum(cssFiles, "gzip") },
};

if (args.includes("--json")) {
  process.stdout.write(`${JSON.stringify({ ...result, jsFiles, cssFiles }, null, 2)}\n`);
} else {
  console.log(`startup JS : ${result.js.files} files, ${kb(result.js.raw)} (gzip ${kb(result.js.gzip)})`);
  console.log(`startup CSS: ${result.css.files} files, ${kb(result.css.raw)} (gzip ${kb(result.css.gzip)})`);
  console.log(`largest startup chunks:`);
  for (const f of jsFiles.slice(0, top)) console.log(`  ${kb(f.raw).padStart(10)}  ${kb(f.gzip).padStart(9)} gz  ${f.file}`);
}
