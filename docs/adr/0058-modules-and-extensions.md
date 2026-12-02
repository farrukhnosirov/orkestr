# ADR-0058 — Modules and external extensions (Orkestr 2.0)

Status: accepted (implemented) — Orkestr 2.0, stages 1–4; see *As built*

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

## As built (Orkestr 2.0)

What the code does at the end of wave 13 (branch `w13/modules`), where it
differs from the decision above, and why.

### Catalog (the single truth: `CATALOG` in `crates/protocol/src/methods/modules.rs`)

The table above was the plan; the code settled these differences:

* `computer` owns only the `computer` area — cursor mode is
  `computer.cursor*` (one wire area).
* `codex` also owns `engines` (parallel Claude Code + Codex engines are
  configured from the Codex panel); `deploy` also owns `environments`;
  `remote` owns `remote`, `devices` and `push`.
* `detective` requires nothing: it reads monitor / deploy data over RPC when
  those modules run and works without them.
* `cluster` owns `node` and `jobs` plus the methods `nodes.enroll|revoke|drain|setPolicy`
  and `models.distribute`, and requires `remote` (node links ride the remote
  tunnel and use the core identity key loaded by `remote`). `nodes.list|info|resources|power`
  and `models.list|import` stay in the core (local node monitor, model store).
* `dashboards` owns `dashboards` only; Mission Control (`dashboard.*`) is core.
* Core areas also include `decisions`, `knowledge`, `budgets`, `robots`,
  `dashboard`, `nodes` and `modules`.
* `ModuleState` gained `starting` (background boot, see below); an external
  module whose backend is starting is `starting` too.
* `moduleCatalog.json` is generated from `CATALOG`
  (`crates/protocol/tests/module_catalog.rs`, part of `npm run gen:protocol`);
  the front end and the NSIS check (`scripts/release/check-nsis-template.ps1`)
  compare against it, so the installer page cannot drift silently.

### What is a module and what is the core

* **17 module crates** under `crates/modules/<id>` (`orkestr-mod-<id>`):
  claude-code, codex, computer, voice, vscode, editor-extensions, deploy,
  monitor, detective, remote, sync, cluster, plugins, marketplace, dashboards,
  architecture, benchmarks. Each implements `orkestr_core::Module`
  (`crates/core/src/module_api.rs`): RPC handlers, method markers with their
  policies, migrations, lazy service creation in `start`, `stop`, emergency /
  recovery / shutdown / project hooks. Recipe and notes:
  `docs/modules/builtin-modules.md`.
* **`crates/app` (`orkestr-app`)**: `start(config)` = core + every module
  crate; `orkestrd` lives here; the desktop and the gateway E2E tests start
  `orkestr_app::start`; `methods.ts` is exported from here (core registry +
  module methods).
* **The core** (`orkestr-core`) links, of the domain crates, only
  `orkestr-insight` (execution replay is core and shares the crate with the
  Architecture Map), `orkestr-node` (local node monitor, model store) and
  `orkestr-trust`, plus the shared crates (domain, protocol, storage, events,
  security, platform, providers, task-engine, agent-runtime, orchestrator,
  vcs, files, snapshots, terminal, memory, cost, context, quality,
  module-host) — checked with `cargo tree -p orkestr-core -e normal`.
* **New crates.** `crates/trust` (`orkestr-trust`: Ed25519 signing, safe
  package archives, the publisher `TrustStore`) was split out of
  `orkestr-plugins` so the core can host external modules without linking the
  wasm plugin host (`wasmtime`); plugins, the marketplace and the module host
  share it. `crates/remote` (`orkestr-remote`) is the remote-access engine
  (tunnel, E2E, devices, pairing, step-up, CIK) moved out of the core; remote
  authorization and the audit of every remote call stay in the core behind
  the `RemoteGate` trait the module publishes.
* **Capabilities between modules** go through the core, never module →
  module: `orkestr_core::agent_engines` (`ClaudeEngine` / `CodexEngine` for
  cursor mode and the parallel engines), typed lookups in the service map
  (`module_service::<T>()`), `on_module_started` for re-wiring.

### Module wire types live with the module (Orkestr 2.1)

In 2.0 only `voice` and `computer` moved their wire types; the other modules
kept theirs in `orkestr-protocol`, so editing a module's params / results
rebuilt the core. In 2.1 every type that only a module (and its own domain
crate) uses moved out of `crates/protocol/src/methods/<area>.rs`:

| module | types now in | moved |
|---|---|---|
| `vscode` | `orkestr_vscode_host::api` (the host returns them) | 28 |
| `editorExtensions` | `orkestr_extensions::api::{extensions, lsp}` | 38 + 9 |
| `deploy` | `orkestr_deploy::api` (also read by `orkestr-plugins`, `orkestr-detective` and the monitor / detective module crates, which depend on `orkestr-deploy`) | 20 |
| `monitor` | `orkestr_monitor::api` (also `orkestr-detective`) | 38 |
| `detective` | `orkestr_detective::api` | 6 |
| `plugins` | `orkestr_plugins::api` (also `orkestr-marketplace`) | 18 |
| `marketplace` | `orkestr_marketplace::api` | 26 |
| `remote` (`remote.*`, `devices.*`) | `orkestr_remote::api`, **with the markers** | 11 |
| `remote` (`push.*`) | `orkestr_mod_remote::api`, with the markers | 9 |
| `sync` | `orkestr_mod_sync::api`, with the markers (the protocol module is gone) | 11 |
| `cluster` (`jobs.*`) | `orkestr_mod_cluster::api::jobs`, with the `jobs.*` markers | 12 |
| `claudeCode` | `orkestr_mod_claude_code::api::{claude_code, claude_engine}` | 25 + 9 |
| `codex` | `orkestr_mod_codex::api` | 25 |
| `dashboards`, `architecture`, `benchmarks` | `orkestr_mod_<id>::api` | 8, 6, 3 |

Each `api` module re-exports the area's remaining protocol types
(`pub use orkestr_protocol::methods::<area>::*`), so module code imports one
path. Wire format and TypeScript are unchanged: ts-rs still writes one file
per type under `packages/protocol/src/generated` (the new crates are in
`exportCrates` of `scripts/gen-protocol.mjs`); the regenerated directory had
the same files with identical content (checked by comparing the
concatenated output before / after). Method names, `module_of_method` and the
catalog did not change. The core's remote-authorization test, which named
the `remote` / `sync` / `jobs` markers, uses stand-in markers with the same
names.

**What stays in `orkestr-protocol`, and why**

* **Event payloads and everything they contain** — `EventKind` names them and
  events stay in the protocol: `VsCodeStatus` / `VsCodeProgress` (+ state,
  installation, running, config), the VS Code bridge payloads,
  `ExtensionsChangedPayload`, `ExtensionInstallProgressPayload`,
  `LspMessagePayload` / `LspStatusPayload` (+ `LspSessionInfo`), deployment
  started / progress, `HealthCheckChangedPayload`, `AlertPayload` (+ `Alert`),
  incident opened / stage changed (+ `Incident`, `Evidence`, `Hypothesis`,
  …), plugin installed / state / call-denied (+ `PluginInfo`, `PluginGrant`),
  `MarketplaceUpdatedPayload`, `DashboardChangedPayload`, remote session /
  device payloads (+ `DeviceInfo`), job assigned / progress / checkpoint /
  migrated, `ArchStats`, the Claude Code / Codex event and status payloads.
* **Types core crates build or read** — the core cannot depend on module
  crates: Claude Code / Codex sessions, status, usage, limits, risks and
  agents (`orkestr-providers` session supervisor and app-server hub,
  `orkestr_core::agent_engines`, incl. `ClaudeEngineStatus`, `EnginesConfig`);
  the architecture map (`orkestr-insight`, shared with execution replay);
  benchmark rows / params (`orkestr-cost`); job specs, placement, state,
  checkpoints and side effects (`orkestr-task-engine` scheduling,
  `orkestr-node` execution); all of `nodes.*` and the cluster worker markers
  in `nodes.rs` (`orkestr-node` calls `node.blob*` through them);
  `RemotePrincipal` (remote authorization in the core); the widget catalogue
  (`widgets.*`, `orkestr_core::widgets`); `Alert` and `Evidence` /
  `Incident` (the mock detective adapter in `orkestr-providers`, and
  `reviews` evidence).
* **Types a crate outside the module's dependency line needs** —
  `DeployLogsResult` (`orkestr-monitor` reads deployment logs and does not
  depend on `orkestr-deploy`), the tunnel frames `ToCore` / `ToGateway` and
  `PushTransport` (the gateway, which does not link the remote engine).

Measured (debug, `-j 6`, `cargo build -p orkestr-app` after touching the
types file; other builds were running on the machine): `vscode` types —
before (`crates/protocol/src/methods/vscode.rs`) **46 crates recompiled,
63 s** (145 s in a later run under the same load as the "after" runs); after
(`crates/vscode-host/src/api.rs`) **3 crates** (`orkestr-vscode-host`,
`orkestr-mod-vscode`, `orkestr-app`), **19–37 s**.

### Fast start: modules boot in the background

The first measurements showed `/health` waiting 40–65 s with every module
enabled, because `lifecycle::boot` started modules one after another before
serving. Now the core serves at once; modules start **concurrently** in the
background (each after its requirements) and report `starting`; a call of a
starting module waits for it (≤ 60 s). `CoreConfig::wait_for_modules` is
`true` in test configs and `false` in the product; hosts wait explicitly with
`CoreHandle::modules_ready(timeout)`. The desktop does not touch module
services directly (only the core's `Services` for *Stop All AI* and
shutdown), so it needs no wait. The first-start probe for a local Ollama
(≈1.2 s on Windows when nothing listens) also left the startup path: the
provider health loop runs it.

### Load fixes found by the measurements

* The Codex `app-server` (with its `cmd`/`node`/`codex` chain, ~200 MB) no
  longer starts with the core: it starts on first use and stops after 10 idle
  minutes.
* The `monitor` module scanned every process of the machine every 5 s
  (0.6 s CPU/min, +180 handles); it now samples machine totals only
  (`NodeMonitor::sample_totals`).

### External modules

As designed (stage 4), plus: `requires` on built-in modules is enforced when
enabling, at startup and on an **update** of an enabled module (the backend is
not started; `modules.list` shows `failed` "waiting for disabled module(s)"
and the module starts by itself once the requirement is enabled); live logs
(`ModuleLog`) and status bar items (`ModuleStatusItem`) are ephemeral events
for the local app only; *Stop All AI* stops every backend and marks it
(`stopReason: emergencyStop`) — nothing restarts by itself; the marketplace
installs package kind `module`.

### Runtime toggling

Every built-in module now starts and stops on the fly (no `restartRequired`
in practice): each recreates its service in `start`. Disabling `detective`
cancels its open investigations; disabling `plugins` interrupts running
plugin calls and removes their agent tools; `remote` suspends its engine so
pairings survive.

### Measured (debug `orkestrd`, idle, `scripts/perf/measure-idle.ps1`, 60 s window)

| | 1.5.0 | 2.0 default modules (2 runs) | 2.0 core only (`ORKESTR_MODULES=core`) |
|---|---|---|---|
| ready (`/health`, first start) | 2954 ms | 1450 / 1129 ms | 1117 ms |
| core working set | 63.0 MB | 49.1 / 48.6 MB | 40.5 MB |
| core private bytes | 28.5 MB | 16.4 / 16.8 MB | 15.1 MB |
| process tree working set | 261.3 MB | **58.6 / 58.0 MB** | 50.0 MB |
| process tree private bytes | 174.8 MB | 18.1 / 18.6 MB | 16.9 MB |
| threads | 32.6 | 27.5 / 27.6 | 26.2 |
| handles | 507 | 336 / 332 | 323 |
| CPU per idle minute | 0.61 s | **0.078 / 0.031 s** | 0.000 s |
| child processes | 5 | 1 (console host) | 1 |

With every module enabled the core is ready in ~2.7–3.0 s (measured before
the Ollama change; before the background boot it was 40–65 s) at ~76 MB for
the process tree.

### Restart of an external core (Orkestr 2.1)

`system.restart` (core area `system`, policy `MethodPolicy::local()`:
admin, this machine only) restarts a core whose host opted in with
`CoreConfig::restart_supported` — `orkestrd` does; the desktop's embedded
core does not (the call answers `conflict`; the app restarts itself with
`app_restart`). The handler answers `{ pid }` and, 300 ms later, cancels
`CoreHandle::restart_requested()`. `orkestrd` then shuts the core down
gracefully (agents interrupted and resumable, terminals and module backends
stopped, `core.json` removed, session ended cleanly), writes a user-private
handoff `<data>/restart-handoff.json` (port + token) and starts the same
executable with the same arguments and environment plus
`ORKESTR_RESTART_HANDOFF=<old pid>` (Unix: `exec`, same pid; Windows: a new
process, the old one exits). The new process takes the handoff (single use,
≤ 2 min old, written by that pid, removed from its environment so agents
never inherit it), binds the **same port** with the **same token**
(`CoreConfig::bind_retry` retries `AddrInUse` for 15 s) and applies
`modules.json` as on any start. Clients keep their URL and token, so the
client's normal reconnect (and `events.replay`) restores every window. There
is no supervised / service mode in `orkestrd`, so no "exit with a restart
code" variant.

The desktop (Settings → Modules, "Restart required") uses it when connected
to an external core (`mode: external`, and in a browser): a themed
confirmation, progress in the banner ("Restarting…", "Waiting for the
service to come back…"), a toast when the new session answers
(`system.info.startedAt` changed) or an error (refusal, closed connection,
no answer within 120 s). Tests: `crates/app/tests/restart.rs` (spawns
`orkestrd` on an ephemeral port, disables a module, restarts, reconnects with
the same URL / token, checks the new session and the module state; an
embedded core refuses), `apps/desktop/src/modules/coreRestart.test.ts` and
`modules.test.tsx`.

### Smaller startup bundle (Orkestr 2.1)

* **Translations load per language.** `i18n/resources.ts` no longer globs
  every locale eagerly; `i18n/bundles/<lang>.ts` (one chunk per language)
  is imported on demand. `main.tsx` mounts the window after `i18nReady`
  (the UI language is loaded), so the first paint never shows raw keys.
  Switching languages loads the other chunk first (`i18n.changeLanguage` is
  wrapped; a loaded language still switches synchronously). The fallback
  language (English) is not downloaded with a Russian UI: a missing key
  (`saveMissing` + `missingKeyHandler`, `saveMissingTo: "all"`) pulls in the
  language it was asked in, then the UI re-renders (`loaded`). Features that
  read texts in several languages load them when used: the Window Library
  search and the command palette's bilingual "Switch Language" title
  (`useAllLanguages(active)`). Tests load every language in
  `src/testSetup.ts`.
* **The voice runtime loads on use.** `features/voice/runtime.ts` wraps the
  controller (speech pipeline, wake word, barge-in, STT / TTS engines,
  intent parser) in a dynamic import; the HUD (`ui/VoiceHudSlot.tsx`, with
  the Jarvis reactor) mounts on first use; `readiness.ts` answers "can a
  spoken command start" without the runtime. `useVoiceBootstrap` (only while
  the voice module is on) loads the config and sound cues, and loads the
  runtime only when voice is enabled in its settings or used (push-to-talk,
  a spoken notification, the orb / boot / cursor speaking).
* Measured with `scripts/perf/measure-bundle.mjs` (entry chunk + its static
  imports, `npm run build` of `apps/desktop`): startup JS **2523 kB →
  1468 kB** (gzip 741 → 444 kB), CSS 341 → 334 kB (gzip 44.7 → 43.2 kB).
  Loaded before the first paint besides that: the UI language, 360 kB
  (`en`, gzip 115 kB) or 621 kB (`ru`, gzip 156 kB) instead of both. The
  voice runtime chunk (65 kB, gzip 22 kB) plus the HUD and reactor chunks
  left the startup set (voice code at startup ≈ 99 → 37 kB by source map:
  stores, settings registry, the boot overlay's palette).

### Known gaps

* A real NSIS installer build with the Modules page was not run in this wave
  (the template check `scripts/release/check-nsis-template.ps1` passes).
* After *Stop All AI* external module backends stay stopped until the user
  starts them (by design).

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
