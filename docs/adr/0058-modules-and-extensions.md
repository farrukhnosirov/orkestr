# ADR-0058 — Modules and external extensions (Orkestr 2.0)

Status: accepted — in progress (Orkestr 2.0, stages 1–4)

Related: ADR-0034 (plugin and widget sandbox), ADR-0040 (marketplace and
package signing), ADR-0048 (updates and the Windows installer), ADR-0025
(VS Code extensions in the native editor).

## Context

Orkestr 1.x starts every subsystem in the core process: the Claude Code and
Codex bridges, voice, VS Code, deploy, monitoring, the gateway, sync, the
cluster worker, plugins, dashboards, benchmarks and more. The owner's goals for
2.0:

1. **Less load on the machine.** A feature the user does not use must not run
   background loops, spawn helper processes or hold memory. The 1.5.0 baseline
   (debug `orkestrd`, idle, fresh data dir, `scripts/perf/measure-idle.ps1`) is
   ~63 MB working set / ~29 MB private bytes / ~33 threads / ~510 handles for
   the core, ~0.6 s CPU per minute, and 5 child processes (the Codex
   `app-server` with its `cmd`/`node`/`codex` chain: ~260 MB working set for the
   whole process tree) — all of it started even if Codex is never used.
2. **Very fast development.** A change in one feature should not rebuild the
   whole core.
3. **Modules are chosen at install time** and can be turned on and off later
   in Settings.
4. **Third-party extensions are full modules with a UI**, not only wasm
   plugins (ADR-0034) or VS Code extensions (ADR-0025).

## Decision

### Concepts

* **Module** — a part of the product that can be turned off: a backend (RPC
  areas, services, background tasks) plus UI (panels, palette commands, menu
  items, settings sections, voice commands, notifications).
  * `builtin` modules live in the core process;
  * `external` modules are third-party: a separate process plus UI in an
    isolated iframe (stage 4).
* **Core** — always on: system, projects, events, settings, ui, layouts, tasks,
  providers, agents, templates, manager, teams, pipeline, merge, reviews,
  consensus, quality, vcs, files, snapshots, terminal, approvals, permissions,
  emergency, secrets, audit, memory, cost, models, context, scheduler, pm, jobs,
  replay, modules (robots stays in the core unless the code proves otherwise).
* Old "plugins" (wasm, ADR-0034) and "VS Code extensions" (Open VSX,
  `crates/extensions`) stay as they are; the new concept for third parties is
  the **external module** (`crates/module-host`).

### Built-in module catalog

| id | RPC areas | requires | default |
|---|---|---|---|
| claudeCode | claudeCode, claudeEngine | — | on |
| codex | codex | — | on |
| computer | computer, cursor | — | off |
| voice | voice, jarvis | — | on |
| vscode | vscode | — | on |
| editorExtensions | extensions, lsp | — | on |
| deploy | deploy | — | on |
| monitor | monitor | — | on |
| detective | detective | monitor | on |
| remote | remote, push (gateway, remote devices) | — | off |
| sync | sync | remote | off |
| cluster | cluster parts of `nodes.*` and the node worker (the local NodeMonitor stays in the core) | — | off |
| plugins | plugins, widgets | — | on |
| marketplace | marketplace | plugins | on |
| dashboards | dashboards, dashboard | — | on |
| architecture | architecture | — | on |
| benchmarks | benchmarks | — | on |

UI-only front-end modules (no backend) are allowed (e.g. browser, database
placeholders). The catalog is owned by the core; the NSIS modules page
(`apps/desktop/src-tauri/windows/installer.nsi`) mirrors ids, defaults and
`requires` and must be updated together with it.

### Protocol

`crates/protocol/src/methods/modules.rs`:

* `ModuleKind { core, builtin, external }`,
  `ModuleState { running, stopped, disabled, failed, restartRequired }`,
  `ModuleInfo { id, kind, enabled, state, requires, requiredBy, areas, version,
  name?, description?, error? }` (built-in names and descriptions come from the
  front-end i18n by id).
* `modules.list {}` → `{ modules }` (read).
* `modules.setEnabled { id, enabled, cascade }` → `{ modules, restartRequired }`
  (local only, write). Turning a module on turns on what it requires; turning
  off a module that enabled modules depend on, without `cascade`, fails with
  `conflict` listing the dependants.
* Event `ModulesChanged { modules }`.
* Error code `module_disabled` (data `{ module }`) for any call into a disabled
  module; the UI shows "Module «X» is turned off" with a *Turn on* button.

### Configuration

* `<config_dir>/modules.json`: `{ "version": 1, "enabled": { "<id>": bool } }`;
  a missing id takes the catalog default.
* **Installer seed:** `CoreConfig.modules_seed: Option<PathBuf>` points to
  `modules.default.json` (same format) next to the executable. When the user
  has no `modules.json` yet, the core copies the seed. The desktop passes
  `current_exe().parent()/modules.default.json` when the file exists; the seed
  is therefore only read on the first start of a profile — later changes are
  made in Settings → Modules.
* Development override: `ORKESTR_MODULES=voice,codex` (only those plus the
  core and their requirements), `ORKESTR_MODULES=core` (only the core) or
  `ORKESTR_MODULES=all`; `CoreConfig.modules_override` does the same for one
  run (test configs enable every module).

### A disabled module costs nothing

* Its background tasks, threads, processes and loops are not started (health
  loops, bridges, auto-refresh, background spawns); its service is created
  lazily where possible.
* Its RPC methods answer `module_disabled`; its events are not produced.
* Toggling at runtime starts/stops its background tasks; a module that cannot
  be stopped safely reports `restartRequired` and applies after a restart.
* Emergency stop, crash recovery and shutdown only consider enabled modules.
* UI: panels, palette commands, menu items, settings sections, voice commands
  and notifications of a disabled module are hidden, and its panel code is not
  loaded (`React.lazy` / `import()`).

### Stage 3 — separate builds (development speed)

* A `Module` trait and a `ModuleHost` (narrow core API for modules: db, events,
  security, settings, paths, RPC method registration with policies, background
  tasks with a `CancellationToken`, typed service lookup of other modules).
* The code of optional modules (`rpc/<area>.rs`, service construction,
  background tasks, `crates/core/tests/<area>_rpc.rs`) moves from
  `crates/core` into `crates/modules/<id>` (`orkestr-mod-<id>`), which depend
  on the core and their domain crate; `crates/core` no longer depends on the
  domain crates of optional modules.
* A new assembly crate `crates/app` (`orkestr-app`): `start(config)` = core +
  registration of all modules; `orkestrd` and other binaries move there, the
  desktop calls `orkestr_app::start`.
* Method types and the policy table of a module live in its crate; the core
  collects the method and policy registry at start; TS generation (Methods map)
  collects core + modules. Shared `Event`s and domain types stay in
  protocol/domain.
* Result: editing a module rebuilds only that module, `orkestr-app` and the
  link step.

### Stage 4 — external modules with UI

* Package `.orkm` (zip, the same safe extraction as `.orkp`):
  `orkestr-module.json` (id, name, version, publisher, `abi = 1`, optional
  `backend { command, args }`, optional `ui { entry }`,
  `permissions[{ capability, scope, reason }]`, `contributes { panels, commands,
  settings, menus, statusBar, voiceCommands }`, `requires`), `signature.json`
  (Ed25519, the same trust chain as plugins and the marketplace), files.
* Backend: a separate process in any language, started with
  `ORKESTR_MODULE_URL` and `ORKESTR_MODULE_TOKEN` (a token scoped to the
  module's granted permissions) and connected to the same WS RPC. A crash never
  takes the core down; restarts are rate-limited; three crashes in a row put
  the module in quarantine; memory/process limits through a Job Object on
  Windows.
* UI: an isolated iframe (`sandbox="allow-scripts"`, own scheme/origin, strict
  CSP), no Tauri access; a `postMessage` bridge to the core client checks every
  call against the module's permissions; theme and design tokens are passed as
  CSS variables.
* Extension points: panels (dock layout and window library), palette commands,
  settings sections, status bar, voice commands, notifications.
* SDK `packages/module-sdk` (TS: `ui` — iframe bridge, `backend` — Node client)
  and the template `examples/modules/hello-module` (Node backend + panel) with
  a build script to `.orkm`.
* Install from a file or through the marketplace (package type `module`), with
  a permission prompt; Settings → Modules lists external modules next to the
  built-in ones (on/off/uninstall).

### Installer

* **NSIS** uses a custom template, `apps/desktop/src-tauri/windows/installer.nsi`
  (`bundle.windows.nsis.template`): Tauri's default template of the CLI in use
  (2.12.1, extracted from the CLI binary — the bundler crate is not in our
  `Cargo.lock`) plus a **Modules** components page after the folder page. The
  core is a read-only entry; each module is a checkbox with a description
  (hover), defaults from the catalog; ticking a module ticks what it requires,
  unticking a requirement unticks its dependants. The page writes
  `$INSTDIR\modules.default.json`. It is not shown in passive (`/P`) or update
  (`/UPDATE`) mode; updates never write the file, silent/passive installs keep
  an existing file and otherwise write the catalog defaults. A real uninstall
  deletes the file (`NSIS_HOOK_POSTUNINSTALL`); `/UPDATE` uninstalls keep it.
  Texts en + ru (`LangString`). Tauri's built-in sections were renamed to hidden
  sections (`"-Install"` etc.) so they are not listed on the page. Every
  Orkestr change in the template is marked `Orkestr:`; when the Tauri CLI is
  upgraded, re-extract its default template and re-apply the marked blocks.
* **MSI** (WiX) has no page: no seed file, so the core uses the catalog
  defaults; the choice is made in Settings → Modules.

### Measurements

`scripts/perf/measure-idle.ps1 -Exe <orkestrd> [-Seconds 60] [-Label x]
[-Env @{...}]` runs a core with a temporary `ORKESTR_HOME`,
`ORKESTR_COMPUTER_BACKEND=mock` and the in-memory secret backend, waits for
`/health`, warms up 20 s and samples the core and its process tree (working
set, private bytes, threads, handles, CPU time of the core and of all
descendants, child processes). It stops only its own process tree (by parent
PID). Comparison: 1.5.0 baseline vs 2.0 with all modules on and with only the
core (`-Env @{ ORKESTR_MODULES = 'core' }`).

## Consequences

* Users who do not need Codex, voice, VS Code or the gateway no longer pay for
  their processes and loops; the core alone is the lower bound of the idle
  footprint.
* Every RPC area belongs either to the core or to exactly one module; new areas
  must pick one. Calls into a disabled module fail fast with `module_disabled`.
* The module catalog exists in two places (the core and the NSIS page). A
  change to ids, defaults or `requires` must update both; the installer page
  only seeds the first start.
* The NSIS template is now ours: a Tauri CLI upgrade requires re-basing it on
  the new default template (diff the marked `Orkestr:` blocks).
* Stage 3 changes the crate graph (`orkestr-app`, `orkestr-mod-*`); binaries and
  the desktop start the app crate instead of the core directly.
* External modules widen the attack surface; they get the same signing and
  trust chain as plugins, scoped tokens, an iframe sandbox without Tauri, and
  process limits.
