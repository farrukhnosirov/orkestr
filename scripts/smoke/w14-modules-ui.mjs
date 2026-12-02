#!/usr/bin/env node
// Wave 14 live check of Orkestr 2.0 modules in the real desktop app
// (infrastructure from phase7-dashboard-screenshots.mjs): launches the
// custom-protocol debug build with an isolated ORKESTR_HOME on a PRIVATE Win32
// desktop (scripts/smoke/w14-desktop-launch.ps1 — nothing appears on the
// user's desktop, no focus / input is taken) and drives the UI only through the
// WebView2 DevTools protocol:
//
//   M1 Settings → Modules lists the 17 built-in modules (state badge, switch)
//   M2 live off/on: Dashboards off → its palette command and panel go (the
//      open panel shows the "Module disabled" placeholder) → "Enable" in the
//      placeholder brings it back
//   M3 cascade: Plugins off asks to disable Marketplace too (themed dialog);
//      Cancel keeps both, "Disable all" turns both off
//   M4 restart-required: Cluster on (Remote follows) → off → on again →
//      "Restart required" banner with a Restart button (confirm dialog shown,
//      then cancelled — the app is not restarted)
//   E1 the example module examples/modules/hello-module is packed with a
//      throw-away test key (never the release key) that the app trusts through
//      ORKESTR_PLUGINS_TRUSTED_KEYS; Settings → Modules → Install from file…
//      → preview (publisher, signer, permissions with reasons) → Install
//   E2 its backend (node) runs as a child of the app, the row shows Running
//   E3 status bar item → its panel: sandboxed iframe on the orkestr-module
//      scheme rendering the project list it got through the bridge; Greet
//      round trip to the backend; status bar text updated by the backend
//   E4 palette command "Hello: greet" reaches the backend; the log dialog
//      shows the backend's log line
//   E5 Stop → backend process gone, contributions hidden, panel placeholder;
//      Start → running again with a new process
//   E6 Remove → confirm → module, files and process gone
//   screenshots (en + ru) + manifest.json with the PASS/FAIL list.
//
// Usage (repo root, Windows) — no Vite needed, the frontend is bundled:
//   npm run build
//   cargo build -p orkestr-desktop --features custom-protocol
//   node scripts/smoke/w14-modules-ui.mjs [--out <dir>] [--visible-desktop]
// ORKESTR_SMOKE_EXE overrides the executable, ORKESTR_SMOKE_CDP_PORT the
// DevTools port. Only processes this script started are ever stopped.

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "..", "..");
const arg = (name) => {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : null;
};
const outDir = resolve(repo, arg("--out") ?? join("docs", "screenshots", "w14-modules"));
const visibleDesktop = process.argv.includes("--visible-desktop");
const targetDir = process.env.CARGO_TARGET_DIR ?? join(repo, "target");
const exe = process.env.ORKESTR_SMOKE_EXE ?? join(targetDir, "debug", "orkestr-desktop.exe");
const cdpPort = Number(process.env.ORKESTR_SMOKE_CDP_PORT ?? 9371);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(outDir, { recursive: true });

const locale = (lang, ns) => JSON.parse(readFileSync(join(repo, "apps", "desktop", "src", "locales", lang, `${ns}.json`), "utf8"));
const L = {};
for (const lang of ["en", "ru"]) L[lang] = { shell: locale(lang, "shell"), mod: locale(lang, "modules"), common: locale(lang, "common"), settings: locale(lang, "settings") };
const MODULE_ID = "orkestr-examples.hello";

// ── checks ───────────────────────────────────────────────────────────────
const checks = [];
function check(id, label, ok, detail = "") {
  checks.push({ id, label, ok: !!ok, detail: String(detail).slice(0, 500) });
  console.log(`${ok ? "PASS" : "FAIL"} ${id} ${label}${detail ? ` — ${String(detail).slice(0, 220)}` : ""}`);
}
async function step(id, label, fn) {
  try {
    await fn();
  } catch (e) {
    check(id, `${label} (step error)`, false, e?.stack ?? String(e));
  }
}
async function waitFor(fn, ms, label) {
  const end = Date.now() + ms;
  for (;;) {
    try {
      const v = await fn();
      if (v) return v;
    } catch {
      /* retry */
    }
    if (Date.now() > end) throw new Error(`timed out: ${label}`);
    await sleep(250);
  }
}

// ── bundle sanity: one React copy (a bad rolldown build once inlined a second
// copy into a shared chunk → "Cannot read properties of null (reading 'useId')"
// and the whole window crashed). The exe embeds dist/ at compile time.
{
  const assets = join(repo, "apps", "desktop", "dist", "assets");
  const reacts = existsSync(assets) ? readdirSync(assets).filter((f) => f.endsWith(".js") && /\.useId=function/.test(readFileSync(join(assets, f), "utf8"))) : [];
  check("B0", "apps/desktop/dist has exactly one React copy (rebuild the exe after `npm run build` if not)", reacts.length === 1, reacts.join(", "));
}

// ── temp dirs, project, module package ───────────────────────────────────
const base = mkdtempSync(join(tmpdir(), "orkestr-w14-ui-"));
const home = join(base, "home");
mkdirSync(home, { recursive: true });
const projectDir = join(base, "hello-app");
mkdirSync(projectDir, { recursive: true });
writeFileSync(join(projectDir, "README.md"), "# hello-app\n");
// Throw-away signing key for this run only (the release key is never used).
const keyFile = join(base, "test-module-key.json");
writeFileSync(keyFile, JSON.stringify({ seed: randomBytes(32).toString("base64") }) + "\n");
const orkm = join(base, "hello.orkm");
const packOut = execFileSync(process.execPath, [join(repo, "scripts", "modules", "pack.mjs"), join(repo, "examples", "modules", "hello-module"), "--out", orkm, "--key", keyFile], {
  cwd: repo,
  encoding: "utf8",
});
const testPub = /public key (\S+)/.exec(packOut)?.[1];
check("E1", "hello-module packed and signed with a throw-away test key", existsSync(orkm) && !!testPub, packOut.trim().split("\n").pop());

// ── launch on a private desktop ──────────────────────────────────────────
const env = {
  ...process.env,
  ORKESTR_HOME: home,
  CODEX_HOME: join(base, "codex-home"),
  ORKESTR_SECRET_BACKEND: "vault-file",
  ORKESTR_COMPUTER_BACKEND: "mock",
  ORKESTR_PLUGINS_TRUSTED_KEYS: testPub ?? "",
  ORKESTR_ALLOW_SECOND_INSTANCE: "1",
  WEBVIEW2_USER_DATA_FOLDER: join(base, "webview2"),
  // A window on a desktop nobody looks at counts as occluded: keep it painting.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort} --disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding`,
};
let appPid = null;
let launcher = null;
if (visibleDesktop) {
  launcher = spawn(exe, [], { env, stdio: "ignore" });
  appPid = launcher.pid;
} else {
  launcher = spawn("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(here, "w14-desktop-launch.ps1"), "-Exe", exe], { env, stdio: ["ignore", "pipe", "pipe"] });
  let out = "";
  launcher.stdout.on("data", (d) => (out += d));
  launcher.stderr.on("data", (d) => (out += d));
  appPid = Number(await waitFor(() => /PID (\d+)/.exec(out)?.[1], 60_000, `launcher (${out})`));
  console.log(`app pid ${appPid} on ${/DESKTOP (\S+)/.exec(out)?.[1]}`);
}

function killApp() {
  if (!appPid) return;
  try {
    execFileSync("taskkill", ["/T", "/F", "/PID", String(appPid)], { stdio: "ignore" });
  } catch {
    /* already gone */
  }
}
/** Child processes of the app (read-only process listing). */
function childProcesses() {
  const out = execFileSync(
    "powershell",
    ["-NoProfile", "-Command", `Get-CimInstance Win32_Process -Filter "ParentProcessId=${appPid}" | ForEach-Object { "$($_.ProcessId)|$($_.Name)|$($_.CommandLine)" }`],
    { encoding: "utf8" },
  );
  return out
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => {
      const [pid, name, ...cmd] = l.split("|");
      return { pid: Number(pid), name, cmd: cmd.join("|") };
    });
}
const backendProcs = () => childProcesses().filter((p) => /^node(\.exe)?$/i.test(p.name) && /backend[\\/]main\.mjs/.test(p.cmd));

// ── RPC ──────────────────────────────────────────────────────────────────
function rpcClient(url, token) {
  const ws = new WebSocket(url);
  let seq = 0;
  const pending = new Map();
  ws.onmessage = (m) => {
    const f = JSON.parse(m.data);
    if (f.type === "res") {
      const p = pending.get(f.id);
      pending.delete(f.id);
      f.ok ? p?.resolve(f.result) : p?.reject(new Error(`${f.error.code}: ${f.error.message}`));
    }
  };
  const frame = (o, id) =>
    new Promise((res, rej) => {
      pending.set(id, { resolve: res, reject: rej });
      ws.send(JSON.stringify(o));
    });
  return {
    open: () =>
      new Promise((res, rej) => {
        ws.onopen = () => frame({ type: "auth", token, id: "a" }, "a").then(res, rej);
        ws.onerror = rej;
      }),
    call: (method, params = {}) => {
      const id = `r${++seq}`;
      return frame({ type: "req", id, method, params }, id);
    },
    close: () => ws.close(),
  };
}

// ── CDP ──────────────────────────────────────────────────────────────────
class Cdp {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.id = 0;
    this.pending = new Map();
    this.console = [];
  }
  async open() {
    await new Promise((r, j) => {
      this.ws.onopen = r;
      this.ws.onerror = j;
    });
    this.ws.onmessage = (m) => {
      const f = JSON.parse(m.data);
      if (f.id && this.pending.has(f.id)) {
        const p = this.pending.get(f.id);
        this.pending.delete(f.id);
        f.error ? p.reject(new Error(f.error.message)) : p.resolve(f.result);
      } else if (f.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(f.params.type)) {
        this.console.push(`${f.params.type}: ${f.params.args.map((a) => a.value ?? a.description ?? "").join(" ")}`);
      } else if (f.method === "Runtime.exceptionThrown") {
        const d = f.params.exceptionDetails;
        this.console.push(`exception: ${d.exception?.description ?? d.text}`);
      }
    };
    await this.send("Runtime.enable");
    await this.send("Page.enable");
  }
  send(method, params = {}, sessionId) {
    const id = ++this.id;
    return new Promise((res, rej) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        rej(new Error(`CDP ${method} timed out`));
      }, 60_000);
      this.pending.set(id, {
        resolve: (v) => (clearTimeout(timer), res(v)),
        reject: (e) => (clearTimeout(timer), rej(e)),
      });
      this.ws.send(JSON.stringify(sessionId ? { id, method, params, sessionId } : { id, method, params }));
    });
  }
  async eval(expr, contextId) {
    const r = await this.send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true, ...(contextId ? { contextId } : {}) });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  }
  async key(key, { ctrl = false } = {}) {
    const code = key.length === 1 ? `Key${key.toUpperCase()}` : key;
    const vk = key.length === 1 ? key.toUpperCase().charCodeAt(0) : { Enter: 13, Escape: 27 }[key];
    for (const type of ["rawKeyDown", "keyUp"]) {
      await this.send("Input.dispatchKeyEvent", { type, modifiers: ctrl ? 2 : 0, key, code, windowsVirtualKeyCode: vk });
    }
  }
  async type(text) {
    await this.send("Input.insertText", { text });
  }
}

const shots = [];
async function capture(cdp, name, note) {
  await sleep(700);
  const file = join(outDir, `${name}.png`);
  const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(file, Buffer.from(data, "base64"));
  const errors = cdp.console.splice(0);
  shots.push({ name, file, note, errors });
  console.log(`shot ${file}${errors.length ? `  — ${errors.length} console message(s)` : ""}`);
}

const J = JSON.stringify;
/** Clicks the first visible element matching `selector` whose text / aria-label equals (or contains) `text`. */
const click = (cdp, selector, text, exact = false) =>
  cdp.eval(`(() => {
    const want = ${J(text)};
    const els = [...document.querySelectorAll(${J(selector)})].filter((e) => e.offsetParent !== null || e.getClientRects().length);
    const match = (s) => (${exact} ? s === want : s.includes(want));
    const el = els.find((e) => match((e.getAttribute("aria-label") ?? "").trim())) ?? els.find((e) => match(e.textContent.trim()));
    if (!el) return false;
    el.scrollIntoView({ block: "center" });
    el.click();
    return true;
  })()`);
const fill = async (cdp, labelText, value) => {
  const ok = await cdp.eval(`(() => {
    const label = [...document.querySelectorAll("label")].find((l) => l.textContent.trim().startsWith(${J(labelText)}));
    const input = label && (label.control ?? document.getElementById(label.htmlFor));
    if (!input) return false;
    input.focus();
    input.select && input.select();
    return true;
  })()`);
  if (!ok) return false;
  await cdp.type(value);
  await sleep(200);
  return true;
};
const text = (cdp, selector) => cdp.eval(`[...document.querySelectorAll(${J(selector)})].map((e) => e.textContent.trim()).join(" | ")`);
const exists = (cdp, selector) => cdp.eval(`!!document.querySelector(${J(selector)})`);

async function palette(cdp, query) {
  await cdp.eval("document.activeElement && document.activeElement.blur && document.activeElement.blur(), true");
  await cdp.key("k", { ctrl: true });
  await sleep(350);
  await cdp.type(query);
  await sleep(500);
}
/** Palette entries shown for `query` (the palette is closed again). */
async function paletteEntries(cdp, query) {
  await palette(cdp, query);
  const entries = await cdp.eval(`[...document.querySelectorAll('[role="option"]')].map((o) => o.textContent.trim())`);
  await cdp.key("Escape");
  await sleep(300);
  return entries;
}
async function runCommand(cdp, query) {
  await palette(cdp, query);
  await cdp.key("Enter");
  await sleep(900);
}

/** The main window's DevTools target (not the orb, HUD or a detached panel). */
async function findMainTarget(port) {
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  for (const t of list.filter((t) => t.type === "page" && !t.url.startsWith("devtools") && !t.url.includes("#/"))) {
    const c = new Cdp(t.webSocketDebuggerUrl);
    try {
      await c.open();
      const label = await c.eval("window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ?? null");
      if (label === "main") return t;
    } catch {
      /* not ready */
    } finally {
      try {
        c.ws.close();
      } catch {
        /* closed */
      }
    }
  }
  return null;
}

/** Opens Settings → Modules. */
async function openModulesSettings(cdp, lang) {
  if (!(await exists(cdp, ".mod-section"))) {
    if (!(await exists(cdp, ".settings-nav__item"))) {
      await cdp.eval(`document.querySelector('button[aria-label=${J(L[lang].shell.titleBar.settings)}]')?.click(), true`);
      await waitFor(() => exists(cdp, ".settings-nav__item"), 10_000, "settings dialog");
    }
    await click(cdp, ".settings-nav__item", L[lang].mod.section.title, true);
  }
  await waitFor(() => exists(cdp, ".mod-section .set-row"), 15_000, "modules section");
  await sleep(400);
}
async function closeSettings(cdp) {
  for (let i = 0; i < 3 && (await exists(cdp, ".settings-nav__item")); i++) {
    await cdp.key("Escape");
    await sleep(400);
  }
}
/** The settings row of a module by its display name. */
const rowExpr = (name) =>
  `[...document.querySelectorAll(".mod-section .set-row")].find((r) => { const t = r.querySelector(".mod-row__title"); return t && t.childNodes[0] && t.childNodes[0].textContent.trim() === ${J(name)}; })`;
const switchOf = (cdp, name) => cdp.eval(`(() => { const r = ${rowExpr(name)}; const s = r && r.querySelector('[role="switch"]'); return s ? s.getAttribute("aria-checked") : null; })()`);
const toggleRow = (cdp, name) => cdp.eval(`(() => { const r = ${rowExpr(name)}; const s = r && r.querySelector('[role="switch"]'); if (!s) return false; s.scrollIntoView({ block: "center" }); s.click(); return true; })()`);
const rowButton = (cdp, name, label) =>
  cdp.eval(`(() => { const r = ${rowExpr(name)}; const b = r && [...r.querySelectorAll("button")].find((x) => x.textContent.trim() === ${J(label)}); if (!b) return false; b.click(); return true; })()`);
const rowText = (cdp, name) => cdp.eval(`(() => { const r = ${rowExpr(name)}; return r ? r.textContent.trim() : null; })()`);
const dialogText = (cdp) => cdp.eval(`[...document.querySelectorAll('[role="alertdialog"], [role="dialog"]')].map((d) => d.textContent.trim()).join(" | ")`);
const dialogButton = (cdp, label) =>
  cdp.eval(`(() => { const ds = [...document.querySelectorAll('[role="alertdialog"], [role="dialog"]')]; for (const d of ds.reverse()) { const b = [...d.querySelectorAll("button")].find((x) => x.textContent.trim() === ${J(label)}); if (b) { b.click(); return true; } } return false; })()`);

/** Reads the DOM of the module frame(s): isolated world in-process, else an OOPIF session. */
async function moduleFrames(cdp, action = "", custom = null) {
  const expr = custom ?? `(() => { ${action}; return JSON.stringify({ url: location.href, lang: document.documentElement.lang, theme: document.documentElement.dataset.theme ?? null, title: document.querySelector("h1")?.textContent ?? "", projects: [...document.querySelectorAll("#projects li")].map((l) => l.textContent), greeting: document.getElementById("greeting")?.textContent ?? "", internals: typeof window.__TAURI_INTERNALS__, parentDom: (() => { try { return !!window.parent.document.body; } catch { return false; } })() }); })()`;
  const out = [];
  const { frameTree } = await cdp.send("Page.getFrameTree");
  const walk = (n, acc) => {
    for (const c of n.childFrames ?? []) {
      acc.push(c.frame);
      walk(c, acc);
    }
    return acc;
  };
  for (const f of walk(frameTree, []).filter((f) => f.url.includes("orkestr-module"))) {
    try {
      const { executionContextId } = await cdp.send("Page.createIsolatedWorld", { frameId: f.id, worldName: "w14" });
      const v = await cdp.eval(expr, executionContextId);
      out.push({ via: "isolated-world", ...(custom ? { value: v } : JSON.parse(v)) });
    } catch {
      /* out-of-process frame: below */
    }
  }
  if (out.length === 0) {
    const { targetInfos } = await cdp.send("Target.getTargets");
    for (const t of targetInfos.filter((x) => x.type === "iframe" && x.url.includes("orkestr-module"))) {
      try {
        const { sessionId } = await cdp.send("Target.attachToTarget", { targetId: t.targetId, flatten: true });
        const r = await cdp.send("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true }, sessionId);
        out.push({ via: "oopif", ...(custom ? { value: r.result.value } : JSON.parse(r.result.value)) });
      } catch {
        /* ignore */
      }
    }
  }
  return out;
}

let exitCode = 0;
let rpc = null;
try {
  const info = await waitFor(() => JSON.parse(readFileSync(join(home, "core.json"), "utf8")), 90_000, "core.json");
  const token = readFileSync(join(home, "core.token"), "utf8").trim();
  rpc = rpcClient(info.url, token);
  await rpc.open();
  await rpc.call("settings.update", { patch: { profileName: "Demo", onboardingCompleted: true, language: "en" } });
  await rpc.call("projects.create", { name: "hello-app", rootPath: projectDir, approvalMode: "SemiAuto" });
  const modState = async (id) => (await rpc.call("modules.list", {})).modules.find((m) => m.id === id);

  const target = await waitFor(() => findMainTarget(cdpPort), 90_000, "webview DevTools target");
  const cdp = new Cdp(target.webSocketDebuggerUrl);
  await cdp.open();
  await cdp.send("Page.reload", { ignoreCache: true });
  await waitFor(() => cdp.eval("!!document.querySelector('.app__body')"), 90_000, "app shell");
  await sleep(3000);
  const en = L.en.mod;
  const nameOf = (lang, id) => L[lang].mod.builtin[id].name;

  // ── M1 list ─────────────────────────────────────────────────────────
  await step("M1", "Settings → Modules", async () => {
    await openModulesSettings(cdp, "en");
    const rows = await cdp.eval(`[...document.querySelectorAll(".mod-section .set-group")][0].querySelectorAll(".set-row").length`);
    const titles = await text(cdp, ".mod-section .mod-row__title");
    const switches = await cdp.eval(`document.querySelectorAll('.mod-section [role="switch"]').length`);
    check("M1", "Settings → Modules lists the 17 built-in modules with a state badge and a switch", rows === 17 && switches >= 17, `${rows} rows, ${switches} switches`);
    const offByDefault = ["computer", "remote", "sync", "cluster"];
    const states = {};
    for (const id of Object.keys(en.builtin)) states[id] = await switchOf(cdp, nameOf("en", id));
    const wrong = Object.entries(states).filter(([id, on]) => (on === "true") === offByDefault.includes(id));
    check("M1", "switches show the catalog defaults (computer, remote, sync, cluster off)", wrong.length === 0, JSON.stringify(wrong));
    check("M1", "every built-in row has a translated name", Object.values(en.builtin).every((b) => titles.includes(b.name)), titles.slice(0, 200));
    await capture(cdp, "settings-modules-en", "Settings → Modules (en): built-in modules, defaults");
  });

  // ── M2 live toggle ──────────────────────────────────────────────────
  await step("M2", "live toggle", async () => {
    const dashTitle = L.en.shell.panels.dashboards.title;
    const openCmd = L.en.shell.palette.openPanel.replace("{{title}}", dashTitle);
    await closeSettings(cdp);
    const before = await paletteEntries(cdp, openCmd);
    await runCommand(cdp, openCmd);
    const panelBefore = await waitFor(() => exists(cdp, ".dsh"), 15_000, "dashboards panel").catch(() => false);
    await openModulesSettings(cdp, "en");
    await toggleRow(cdp, nameOf("en", "dashboards"));
    const off = await waitFor(async () => (await modState("dashboards"))?.enabled === false, 15_000, "dashboards off").catch(() => false);
    await sleep(600);
    const badge = await rowText(cdp, nameOf("en", "dashboards"));
    check("M2", "switching Dashboards off applies live (core + row badge)", off && badge.includes(en.state.disabled), badge);
    await closeSettings(cdp);
    const after = await paletteEntries(cdp, openCmd);
    check("M2", "its palette command disappears", before.some((e) => e.includes(dashTitle)) && !after.some((e) => e.includes(dashTitle)), `before ${J(before.slice(0, 3))}, after ${J(after.slice(0, 3))}`);
    const placeholder = await waitFor(() => exists(cdp, ".mod-disabled"), 10_000, "placeholder").catch(() => false);
    const dshGone = !(await exists(cdp, ".dsh"));
    check("M2", "the open Dashboards panel shows the “Module disabled” placeholder instead of its code", panelBefore && placeholder && dshGone, await text(cdp, ".mod-disabled"));
    await capture(cdp, "module-disabled-placeholder-en", "Dashboards panel after the module was switched off");
    await click(cdp, ".mod-disabled button", en.actions.enable, true);
    const back = await waitFor(async () => (await modState("dashboards"))?.state === "running", 15_000, "dashboards on").catch(() => false);
    const dsh = await waitFor(() => exists(cdp, ".dsh"), 15_000, "dashboards back").catch(() => false);
    check("M2", "“Enable” in the placeholder turns the module on and the panel comes back", back && dsh);
  });

  // ── M3 cascade ──────────────────────────────────────────────────────
  await step("M3", "cascade", async () => {
    await openModulesSettings(cdp, "en");
    const plugins = nameOf("en", "plugins");
    await toggleRow(cdp, plugins);
    const prompt = await waitFor(() => exists(cdp, '[role="alertdialog"]'), 5_000, "cascade prompt").catch(() => false);
    const body = await dialogText(cdp);
    const wantTitle = en.cascade.title.replace("{{name}}", plugins);
    check("M3", "turning Plugins off asks first and names Marketplace", prompt && body.includes(wantTitle) && body.includes(nameOf("en", "marketplace")), body);
    await capture(cdp, "modules-cascade-prompt-en", "Cascade prompt: disabling Plugins also disables Marketplace");
    await dialogButton(cdp, L.en.common.actions.cancel);
    await sleep(800);
    const keep = (await modState("plugins"))?.enabled && (await modState("marketplace"))?.enabled;
    check("M3", "Cancel keeps both modules on", keep && (await switchOf(cdp, plugins)) === "true");
    await toggleRow(cdp, plugins);
    await waitFor(() => exists(cdp, '[role="alertdialog"]'), 5_000, "cascade prompt 2");
    await dialogButton(cdp, en.cascade.confirm);
    const both = await waitFor(async () => !(await modState("plugins"))?.enabled && !(await modState("marketplace"))?.enabled, 15_000, "both off").catch(() => false);
    await sleep(600);
    check("M3", "“Disable all” turns Plugins and Marketplace off (switches follow)", both && (await switchOf(cdp, plugins)) === "false" && (await switchOf(cdp, nameOf("en", "marketplace"))) === "false");
    await toggleRow(cdp, nameOf("en", "marketplace"));
    const on = await waitFor(async () => (await modState("plugins"))?.enabled && (await modState("marketplace"))?.enabled, 15_000, "both on").catch(() => false);
    check("M3", "turning Marketplace on turns Plugins on too", on, `${(await modState("plugins"))?.state}/${(await modState("marketplace"))?.state}`);
  });

  // ── M4 restart required ─────────────────────────────────────────────
  await step("M4", "restart required", async () => {
    await openModulesSettings(cdp, "en");
    const cluster = nameOf("en", "cluster");
    await toggleRow(cdp, cluster);
    // Sample the states while the core starts remote, then cluster: cluster must never claim "restartRequired" on its first start.
    const seen = new Set();
    const on = await waitFor(async () => {
      const [c, r] = [await modState("cluster"), await modState("remote")];
      if (c?.enabled) seen.add(c.state);
      return c?.state === "running" && r?.state === "running";
    }, 20_000, "cluster on").catch(() => false);
    check("M4", "turning Cluster on turns Remote access on too; both reach running (never restartRequired on the way)", on && !seen.has("restartRequired"), `cluster states seen ${J([...seen])}; remote ${(await modState("remote"))?.state}`);
    await sleep(800);
    await toggleRow(cdp, cluster);
    await waitFor(async () => !(await modState("cluster"))?.enabled, 15_000, "cluster off");
    await sleep(800);
    await toggleRow(cdp, cluster);
    const st = await waitFor(async () => {
      const m = await modState("cluster");
      return m?.enabled && m.state !== "starting" ? m.state : null;
    }, 15_000, "cluster again");
    await sleep(800);
    const banner = await text(cdp, ".mod-banner");
    const hasButton = await cdp.eval(`!![...document.querySelectorAll(".mod-banner button")].find((b) => b.textContent.trim() === ${J(en.restart.button)})`);
    check("M4", "re-enabling Cluster reports restartRequired and shows the banner with a Restart button", st === "restartRequired" && banner.includes(en.restart.title) && hasButton, `state ${st}; banner “${banner}”`);
    await capture(cdp, "modules-restart-banner-en", "Restart required banner after re-enabling Cluster");
    await click(cdp, ".mod-banner button", en.restart.button, true);
    const confirmShown = await waitFor(() => exists(cdp, '[role="alertdialog"]'), 5_000, "restart confirm").catch(() => false);
    check("M4", "Restart asks for confirmation first (cancelled here)", confirmShown && (await dialogText(cdp)).includes(en.restart.confirmTitle), await dialogText(cdp));
    await dialogButton(cdp, L.en.common.actions.cancel);
    await sleep(500);
  });

  // ── E1 install from file ────────────────────────────────────────────
  let firstBackend = null;
  await step("E1", "install from file", async () => {
    await openModulesSettings(cdp, "en");
    await click(cdp, ".mod-section button", en.install.open, true);
    await waitFor(() => exists(cdp, ".mod-install"), 5_000, "install dialog");
    await fill(cdp, en.install.file, orkm);
    await click(cdp, ".mod-install .dialog__footer button", en.install.check, true);
    const preview = await waitFor(() => exists(cdp, ".mod-install__preview"), 20_000, "preview").catch(() => false);
    const pv = await text(cdp, ".mod-install");
    const trusted = await exists(cdp, ".mod-install__trust--ok");
    check("E1", "preview: name, publisher, version, trusted signer, fingerprint", preview && pv.includes("Hello Module") && pv.includes("Orkestr examples") && pv.includes("0.1.0") && trusted && (await exists(cdp, ".mod-install .mp-fingerprint")), pv.slice(0, 300));
    check("E1", "permission prompt lists every permission with the publisher's reason + backend warning", ["Shows the list of your projects.", "Runs a small Node.js helper", "Counts task status changes", "Shows a greeting notification."].every((s) => pv.includes(s)) && pv.includes(en.install.backendNote), pv.slice(300, 900));
    const fit = await cdp.eval(`(() => { const d = document.querySelector(".mod-install").getBoundingClientRect(); const b = [...document.querySelectorAll(".mod-install .dialog__footer button")].map((x) => x.getBoundingClientRect()); return { top: Math.round(d.top), bottom: Math.round(d.bottom), vh: innerHeight, buttonsBottom: Math.round(Math.max(...b.map((r) => r.bottom))) }; })()`);
    check("E1", "the preview fits the window: header and Install / Cancel buttons visible (body scrolls)", fit.top >= 0 && fit.bottom <= fit.vh && fit.buttonsBottom <= fit.vh, J(fit));
    await capture(cdp, "module-install-preview-en", "Install a module from file: preview with permissions (hello-module)");
    const enableAfter = await cdp.eval(`(() => { const l = [...document.querySelectorAll(".mod-install__check")].find((x) => x.textContent.includes(${J(en.install.enableAfter)})); return l ? l.querySelector("input").checked : null; })()`);
    await click(cdp, ".mod-install .dialog__footer button", en.install.install, true);
    const running = await waitFor(async () => (await modState(MODULE_ID))?.state === "running", 60_000, "module running").catch(() => false);
    check("E1", "Install (with “Enable after installing”) → installed, enabled and running", enableAfter === true && running, J(await modState(MODULE_ID)));
  });

  await step("E2", "backend process", async () => {
    await sleep(800);
    const row = await rowText(cdp, "Hello Module");
    check("E2", "external row: Running, External, version, Stop / Log / Remove", !!row && [en.state.running, en.section.external, "v0.1.0", en.external.stop, en.external.logs, en.section.remove].every((s) => row.includes(s)), row);
    await capture(cdp, "settings-modules-external-en", "Settings → Modules with the external Hello module running");
    const procs = await waitFor(() => backendProcs().length > 0 && backendProcs(), 20_000, "backend process").catch(() => []);
    firstBackend = procs[0]?.pid ?? null;
    check("E2", "its backend (node backend/main.mjs) runs as a child process of the app (supervisor)", procs.length === 1, J(procs));
  });

  // ── E3 panel, bridge, backend round trip, status bar ───────────────
  await step("E3", "panel + status bar", async () => {
    await closeSettings(cdp);
    const status = `[data-module-status=${J(MODULE_ID)}]`;
    const item = await waitFor(() => exists(cdp, status), 10_000, "status item").catch(() => false);
    check("E3", "status bar item “Hello” shown", item && (await text(cdp, status)).includes("Hello"), await text(cdp, status));
    await cdp.eval(`document.querySelector(${J(status)})?.click(), true`);
    const frame = await waitFor(() => exists(cdp, `iframe[data-module-frame=${J(MODULE_ID)}]`), 15_000, "module frame").catch(() => false);
    const attrs = await cdp.eval(`(() => { const f = document.querySelector(${J(`iframe[data-module-frame="${MODULE_ID}"]`)}); return f ? { src: f.getAttribute("src"), sandbox: f.getAttribute("sandbox") } : null; })()`);
    check("E3", "status bar item opens the panel: iframe sandbox=allow-scripts on the orkestr-module scheme", frame && attrs?.sandbox === "allow-scripts" && /orkestr-module/.test(attrs?.src ?? ""), J(attrs));
    const fr = await waitFor(async () => {
      const f = (await moduleFrames(cdp))[0];
      return f && f.projects.length > 0 ? f : null;
    }, 20_000, "frame rendered").catch(async () => (await moduleFrames(cdp))[0]);
    check("E3", "the page rendered its title and the project list from projects.list (bridge)", fr?.title === "Hello from a module" && fr?.projects.includes("hello-app"), J(fr));
    // Tauri injects its init script into every frame, so the object may exist; what matters is that IPC is refused.
    const probe = `new Promise((res) => { const ti = window.__TAURI_INTERNALS__; if (!ti || typeof ti.invoke !== "function") return res("unavailable"); const t = setTimeout(() => res("no answer"), 5000); try { Promise.resolve(ti.invoke("core_connection")).then(() => { clearTimeout(t); res("ANSWERED"); }, (e) => { clearTimeout(t); res("refused: " + String(e).slice(0, 120)); }); } catch (e) { clearTimeout(t); res("threw: " + String(e).slice(0, 120)); } })`;
    const ipc = (await moduleFrames(cdp, "", probe))[0];
    check("E3", "frame isolation: Tauri IPC refused from the module page, parent DOM unreachable", ipc?.via === "oopif" && ipc.value !== "ANSWERED" && fr?.parentDom === false, `ipc ${ipc?.value} (via ${ipc?.via}); __TAURI_INTERNALS__ ${fr?.internals}; parentDom ${fr?.parentDom}`);
    await moduleFrames(cdp, `const i = document.getElementById("name"); i.value = "W14"; document.getElementById("greet").click()`);
    const greeted = await waitFor(async () => {
      const f = (await moduleFrames(cdp))[0];
      return f?.greeting ? f : null;
    }, 15_000, "greeting").catch(async () => (await moduleFrames(cdp))[0]);
    check("E3", "Greet → backend answers through modules.invoke", greeted?.greeting === "Hello, W14!", greeted?.greeting);
    const st = await waitFor(async () => ((await text(cdp, status)).includes("×1") ? text(cdp, status) : null), 10_000, "status text").catch(() => text(cdp, status));
    check("E3", "the backend updated its status bar item (Hello ×1)", st.includes("Hello ×1"), st);
    await capture(cdp, "module-hello-panel-en", "Hello module panel (iframe, orkestr-module scheme) after Greet; status bar item updated by the backend");
  });

  // ── E4 command + logs ────────────────────────────────────────────────
  await step("E4", "command + logs", async () => {
    const entries = await paletteEntries(cdp, "Hello: greet");
    check("E4", "palette lists the module's commands", entries.some((e) => e.includes("Hello: greet")), J(entries.slice(0, 5)));
    await runCommand(cdp, "Hello: greet");
    const status = `[data-module-status=${J(MODULE_ID)}]`;
    const st = await waitFor(async () => ((await text(cdp, status)).includes("×2") ? text(cdp, status) : null), 10_000, "status ×2").catch(() => text(cdp, status));
    check("E4", "“Hello: greet” runs in the backend (command:greet) — status Hello ×2", st.includes("×2"), st);
    await openModulesSettings(cdp, "en");
    await rowButton(cdp, "Hello Module", en.external.logs);
    const logs = await waitFor(async () => {
      const t = await dialogText(cdp);
      return t.includes("greeting #2") ? t : null;
    }, 15_000, "log line").catch(() => dialogText(cdp));
    check("E4", "the log dialog shows the backend's log line", logs.includes("greeting #2 from a command"), logs.slice(0, 300));
    await capture(cdp, "module-logs-en", "Log dialog of the Hello module");
    await cdp.key("Escape");
    await sleep(500);
    if (await exists(cdp, ".mod-section")) await sleep(100);
    else await openModulesSettings(cdp, "en");
  });

  // ── E5 stop / start ─────────────────────────────────────────────────
  await step("E5", "stop / start", async () => {
    await openModulesSettings(cdp, "en");
    await rowButton(cdp, "Hello Module", en.external.stop);
    const stopped = await waitFor(async () => (await modState(MODULE_ID))?.state === "stopped", 20_000, "stopped").catch(() => false);
    const gone = await waitFor(() => backendProcs().length === 0, 15_000, "backend gone").catch(() => false);
    const status = `[data-module-status=${J(MODULE_ID)}]`;
    check("E5", "Stop → state stopped, backend process gone, status bar item hidden", stopped && gone && !(await exists(cdp, status)), `${(await modState(MODULE_ID))?.state}; procs ${J(backendProcs())}`);
    await closeSettings(cdp);
    const ph = await text(cdp, ".mod-disabled, .module-placeholder, .empty-state");
    check("E5", "the open panel shows “not running” with Start instead of the page", !(await exists(cdp, `iframe[data-module-frame=${J(MODULE_ID)}]`)) && ph.includes(en.external.notRunningTitle.replace("{{name}}", "Hello Module")), ph.slice(0, 200));
    await capture(cdp, "module-stopped-placeholder-en", "Hello panel while the module is stopped");
    await openModulesSettings(cdp, "en");
    await rowButton(cdp, "Hello Module", en.external.start);
    const running = await waitFor(async () => (await modState(MODULE_ID))?.state === "running", 30_000, "running again").catch(() => false);
    const procs = await waitFor(() => backendProcs().length > 0 && backendProcs(), 20_000, "new backend").catch(() => []);
    check("E5", "Start → running again with a new backend process", running && procs.length === 1 && procs[0].pid !== firstBackend, `${firstBackend} → ${procs[0]?.pid}`);
  });

  // ── ru screenshots ──────────────────────────────────────────────────
  await step("R1", "ru", async () => {
    await rpc.call("settings.update", { patch: { language: "ru" } });
    await sleep(2500);
    await closeSettings(cdp);
    await openModulesSettings(cdp, "ru");
    const ru = L.ru.mod;
    const titles = await text(cdp, ".mod-section .mod-row__title");
    const sectionText = await text(cdp, ".mod-section");
    check("R1", "[ru] Settings → Modules translated (names, states, buttons)", Object.values(ru.builtin).every((b) => titles.includes(b.name)) && sectionText.includes(ru.section.builtinTitle) && sectionText.includes(ru.install.open) && sectionText.includes(ru.state.running), titles.slice(0, 200));
    const leftovers = Object.values(en.builtin)
      .map((b) => b.name)
      .filter((n) => !Object.values(ru.builtin).some((r) => r.name === n) && titles.includes(n));
    check("R1", "[ru] no English module names left", leftovers.length === 0, leftovers.join(", "));
    await capture(cdp, "settings-modules-ru", "Настройки → Модули (ru)");
    await cdp.eval(`document.querySelector(".mod-section .mod-row__title")?.closest(".set-row")?.scrollIntoView(), true`);
    await cdp.eval(`(() => { const r = ${rowExpr("Hello Module")}; r && r.scrollIntoView({ block: "center" }); return true; })()`);
    await capture(cdp, "settings-modules-external-ru", "Настройки → Модули: внешний модуль (ru)");
    await closeSettings(cdp);
    const fr = await waitFor(async () => {
      const f = (await moduleFrames(cdp))[0];
      return f?.lang === "ru" && f.title === "Привет от модуля" ? f : null;
    }, 15_000, "ru frame").catch(async () => (await moduleFrames(cdp))[0]);
    check("R1", "[ru] the module page follows the app language (lang=ru, Russian texts)", fr?.lang === "ru" && fr?.title === "Привет от модуля", J(fr));
    const st = await text(cdp, `[data-module-status=${J(MODULE_ID)}]`);
    check("R1", "[ru] status bar item in Russian", st.includes("Привет"), st);
    await capture(cdp, "module-hello-panel-ru", "Панель модуля «Привет» (ru)");
    await rpc.call("settings.update", { patch: { language: "en" } });
    await sleep(2000);
  });

  // ── E6 remove ──────────────────────────────────────────────────────
  await step("E6", "remove", async () => {
    await openModulesSettings(cdp, "en");
    await rowButton(cdp, "Hello Module", en.section.remove);
    const confirmText = await waitFor(() => dialogText(cdp), 5_000, "remove confirm").catch(() => "");
    check("E6", "Remove asks for confirmation", confirmText.includes(en.remove.title.replace("{{name}}", "Hello Module")), confirmText.slice(0, 200));
    await dialogButton(cdp, en.remove.confirm);
    const removed = await waitFor(async () => !(await modState(MODULE_ID)), 20_000, "removed").catch(() => false);
    const gone = await waitFor(() => backendProcs().length === 0, 15_000, "backend gone").catch(() => false);
    const leftDirs = [];
    const scan = (dir, depth) => {
      if (depth > 4 || !existsSync(dir)) return;
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        if (!e.isDirectory()) continue;
        const p = join(dir, e.name);
        if (e.name === MODULE_ID) leftDirs.push(p);
        else scan(p, depth + 1);
      }
    };
    scan(home, 0);
    await sleep(600);
    check("E6", "module removed: not listed, backend gone, files gone, row and status item gone", removed && gone && leftDirs.length === 0 && !(await rowText(cdp, "Hello Module")) && !(await exists(cdp, `[data-module-status=${J(MODULE_ID)}]`)), `dirs ${J(leftDirs)}; procs ${J(backendProcs())}`);
    await capture(cdp, "settings-modules-after-remove-en", "Settings → Modules after removing the external module");
  });

  const consoleErrors = shots.flatMap((s) => s.errors);
  check("X", "no console errors / exceptions in the app during the walkthrough", consoleErrors.filter((e) => !/warning/.test(e)).length === 0, consoleErrors.slice(0, 5).join(" || "));
} catch (e) {
  exitCode = 1;
  console.error(e);
  check("X", "walkthrough completed", false, e?.message ?? String(e));
} finally {
  try {
    rpc?.close();
  } catch {
    /* closed */
  }
  killApp();
  await sleep(2500);
  for (let i = 0; i < 10; i++) {
    try {
      rmSync(base, { recursive: true, force: true });
      break;
    } catch {
      await sleep(1000);
    }
  }
  const manifest = {
    script: "scripts/smoke/w14-modules-ui.mjs",
    date: new Date().toISOString(),
    desktop: visibleDesktop ? "user" : "private",
    passed: checks.filter((c) => c.ok).length,
    failed: checks.filter((c) => !c.ok).length,
    checks,
    screenshots: shots,
  };
  writeFileSync(join(outDir, "manifest.json"), JSON.stringify(manifest, null, 2));
  console.log(`manifest: ${join(outDir, "manifest.json")} — ${manifest.passed} passed, ${manifest.failed} failed`);
  if (exitCode || manifest.failed) process.exitCode = 1;
}
