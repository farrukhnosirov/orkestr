# Built-in modules as separate crates (Orkestr 2.0, stage 3)

> Status: **done (Orkestr 2.0).** The module API, the build crate
> `orkestr-app` and the module crates exist; all 17 catalogue modules are
> crates under `crates/modules/<id>` (voice, computer; claudeCode, codex,
> vscode, editorExtensions, architecture, benchmarks; deploy, monitor,
> detective, plugins, marketplace, dashboards; remote, sync, cluster) and
> start in the background. `cargo tree -p orkestr-core -e normal` lists, of
> the domain crates, only `orkestr-insight` (replay), `orkestr-node` (local
> node monitor, model store) and `orkestr-trust` (external modules). New
> modules follow the recipe below.

Goal: **editing an optional module rebuilds only its crate, `orkestr-app`
and the final link — never `orkestr-core`.** The core no longer depends on
the domain crates of moved modules (`cargo tree -p orkestr-core` must not
list them).

## Layout

```text
crates/core            orkestr-core     always-on core + module API (no optional domain crates)
crates/trust           orkestr-trust    publisher trust chain (signatures, trust store, package archives)
                                        shared by plugins, the marketplace and external modules
crates/modules/<id>    orkestr-mod-<id> one built-in module: handlers, service wiring, policies, tests
crates/<domain>        orkestr-<domain> the module's engine (unchanged; may own the module's wire types)
crates/app             orkestr-app      core + every module crate: start(), orkestrd, methods.ts export
apps/desktop/src-tauri                  calls orkestr_app::start
```

Dependency direction: `app → mod-<id> → core → protocol/domain/...`, and
`mod-<id> → <domain crate>`. Never `core → mod-*`, never `mod-a → mod-b`.

Workspace members are listed one by one in the root `Cargo.toml`
(`crates/modules/*` is a glob; `crates/modules` has no manifest, so a
`crates/*` glob would fail on it). **Add every new crate to `members` and
`default-members`, and its `orkestr-mod-<id> = { path = … }` line to
`[workspace.dependencies]`.**

## The module API (`crates/core/src/module_api.rs`)

```rust
#[async_trait]
pub trait Module: Send + Sync + 'static {
    fn id(&self) -> &'static str;                           // catalogue id
    fn register_rpc(&self, router: &mut RpcRouter);         // always registered; the gate refuses them while disabled
    fn methods(&self) -> Vec<ModuleMethod>;                 // descriptor + policy of every method
    fn migrations(&self) -> Vec<Migration> { vec![] }
    fn restartable(&self) -> bool { true }                  // false → re-enable reports restartRequired
    async fn start(&self, ctx: &ModuleCtx) -> Result<u64, String>;   // create services here (lazy)
    async fn stop(&self, ctx: &ModuleCtx) -> ModuleStop { Clean }    // stop + withdraw services
    async fn on_emergency_stop(&self, services: &Services) -> usize { 0 }
    fn recovery_hooks(&self) -> Vec<Arc<dyn RecoveryHook>> { vec![] }
    async fn shutdown(&self, ctx: &ModuleCtx) {}
    async fn on_module_started(&self, ctx: &ModuleCtx, other: &'static str) {}
}
```

* `ModuleCtx`: `db()`, `events()`, `security()`, `settings()`, `paths()`,
  `platform()`, `services()` (the whole core, for providers / tasks / …),
  `weak_services()` (for callbacks stored inside module services — no
  reference cycle), `token()` (cancelled on stop / core shutdown), `spawn()`
  (a task that ends with the module), `provide()` / `service::<T>()` /
  `withdraw()` (the typed service map), `is_active(id)`.
* **Lazy services**: `start` builds the service and `ctx.provide(Arc::new(svc))`;
  `stop` stops it and `ctx.withdraw::<Svc>()`. While the module is off the
  service does not exist (`Services::module_services` has no entry).
* Handlers: `orkestr_core::module_api::require_service::<Svc>(&ctx.services, ID)?`
  (answers `conflict {module}` if the module is enabled but not running —
  a disabled module never reaches the handler: `module_disabled`).
* `orkestr_core::start_with(config, linked)` checks every module against the
  catalogue (`CATALOG` in `crates/protocol/src/methods/modules.rs` stays the
  single truth about ids, areas, dependencies, defaults): unknown id, a
  method outside the module's areas, a duplicate or a policy conflict fail
  the start. `orkestr_core::start(config)` = no module crates (core tests).
* Lifecycle (`crates/core/src/modules/lifecycle.rs`): a linked module starts
  / stops through the trait; an enabled module whose crate is not linked
  (core-only builds, e.g. the core's tests) reports `failed`.
  After a module crate starts, every other running module crate gets
  `on_module_started(other)`. *Stop All AI* (`rpc/emergency.rs`), crash
  recovery and `CoreHandle::shutdown` call the hooks of running module crates.
* Policies: `orkestr_protocol::policy::register_module_methods` (process-wide,
  idempotent) — `policy_for` keeps working everywhere (remote authz, module
  tokens, widgets, plugins). Helpers: `MethodPolicy::{read, write, expensive,
  dangerous, admin_step_up, emergency, local, worker}`, `verb_default(name)`
  (the area-default rule of the core: read verbs → read, else write).
* Method markers outside the protocol: `orkestr_protocol::rpc_method!(Marker,
  "area.verb", Params, Result);` and `ModuleMethod::of::<Marker>(policy)`.

## TypeScript

* Types keep their file names in `packages/protocol/src/generated` (ts-rs
  names files after the type), so the frontend does not change.
* `methods.ts` is written by `orkestr-app` (`export_bindings` test:
  core registry + `builtin_modules()` methods). `orkestr-protocol`'s
  `export_bindings` no longer writes it.
* Regenerate: `npm run gen:protocol` (runs `cargo test --lib export_bindings`
  for every crate in `exportCrates` of `scripts/gen-protocol.mjs`: the
  protocol, the crates that own module wire types — see the table below —
  and `orkestr-app`) — or those cargo commands by hand. Add the crate that
  owns a moved module's types to `exportCrates`.
* Check: `git status packages/protocol/src/generated` — moved types must not
  change; `methods.ts` only changes order (module methods come last, in
  `builtin_modules()` order).

## Where a module's wire types live (Orkestr 2.1)

Editing a module's params / results rebuilds only the crate that owns them,
the module crate and `orkestr-app` — not the core. Each `api` module
re-exports what stayed in the protocol for its area
(`pub use orkestr_protocol::methods::<area>::*`), so module code imports one
path.

| module | method params / results (and markers) | stays in `orkestr_protocol::methods::<area>` |
|---|---|---|
| `voice` | `orkestr_voice::api` | `VoiceCommand` (events) |
| `computer` | `orkestr_computer::api::{computer, cursor, jarvis}` | `ComputerCommand`, `ComputerCursor`, `JarvisMessage` (events) |
| `vscode` | `orkestr_vscode_host::api` | `VsCodeStatus`, `VsCodeProgress`, bridge payloads (events) |
| `editorExtensions` | `orkestr_extensions::api::{extensions, lsp}` | extension / LSP event payloads |
| `deploy` | `orkestr_deploy::api` | deployment events; `DeployLogsResult` (`orkestr-monitor`) |
| `monitor` | `orkestr_monitor::api` | `Alert*`, health-check events (also the mock detective in `orkestr-providers`) |
| `detective` | `orkestr_detective::api` | `Incident`, `Evidence`, … (events, `reviews`, mock detective) |
| `plugins` | `orkestr_plugins::api` | `PluginInfo`, plugin events; `widgets.*` (core widget catalogue) |
| `marketplace` | `orkestr_marketplace::api` | `MarketplaceUpdatedPayload` |
| `dashboards` | `orkestr_mod_dashboards::api` | `DashboardChangedPayload` |
| `architecture` | `orkestr_mod_architecture::api` | the map types (`orkestr-insight`, core) |
| `benchmarks` | `orkestr_mod_benchmarks::api` | rows / params (`orkestr-cost`, core) |
| `claudeCode` | `orkestr_mod_claude_code::api::{claude_code, claude_engine}` | sessions, status, usage, risks, agents (`orkestr-providers`, `agent_engines`, events) |
| `codex` | `orkestr_mod_codex::api` | sessions, status, limits, `EnginesConfig` (`orkestr-providers`, `agent_engines`, events) |
| `remote` | `orkestr_remote::api` (`remote.*`, `devices.*` + markers), `orkestr_mod_remote::api` (`push.*` + markers) | `RemotePrincipal` (core authz), `DeviceInfo` + session / device events, tunnel frames and `PushTransport` (gateway) |
| `sync` | `orkestr_mod_sync::api` (+ markers) | — (no protocol module) |
| `cluster` | `orkestr_mod_cluster::api::jobs` (`jobs.*` + markers) | job specs / state / checkpoints (`orkestr-task-engine`, `orkestr-node`), all of `nodes.*` and `node.*` markers (`orkestr-node`) |

Measured (debug, `-j 6`, `cargo build -p orkestr-app` after touching the
types file): `vscode` types in the protocol — 46 crates recompiled, 63–145 s;
in `crates/vscode-host/src/api.rs` — 3 crates, 19–37 s.

Rule of thumb: a type stays in the protocol when an event payload contains
it, when a crate the core links builds or reads it, or when a crate outside
the module's dependency line needs it (the gateway). Everything else lives
with the module — in its domain crate when that crate returns it, else in
the module crate.

## Recipe: move area(s) X of module `<id>` out of the core

1. **Inventory.** `grep -rn "services\.<field>\|rpc::<area>\|orkestr_<domain>" crates/core apps/desktop/src-tauri crates/gateway`.
   List: `rpc/<area>.rs`, the service construction in `lib.rs`, the
   `Services` field(s), the lifecycle arms (`start_module` / `stop_module`),
   emergency (`rpc/emergency.rs`), shutdown (`CoreHandle::shutdown_inner`),
   recovery hooks, migrations in `migrations::all()`, `crates/core/tests/<area>_rpc.rs`,
   other core code that reads the service (these need a hook or a typed lookup).
2. **Wire types.** `crates/protocol/src/methods/<area>.rs`:
   * types used by `EventKind` (event payloads), by crates the core links or
     by crates outside the module's dependency line, and their dependencies,
     **stay** in the protocol file (trim it to them);
   * types used by the domain crate move into the domain crate
     (`crates/<domain>/src/api.rs` or `api/<area>.rs`, `pub use` the event
     types back from the protocol); if the domain crate does not use them,
     they go into the module crate (`crates/modules/<id>/src/api.rs`);
   * the `method!` markers go to `crates/modules/<id>/src/methods/<area>.rs`
     as `rpc_method!` + a `methods()` table with policies (copy the policies
     from `policy.rs`: explicit entries + `area_default`; then delete them
     from `policy.rs` and from its tests);
   * remove the area's entries from `registry()` in `methods/mod.rs`.
   Rewrite imports with sed (`orkestr_protocol::methods::<area>` →
   `crate::api::<area>` inside the domain crate, `orkestr_<domain>::api::<area>`
   in its tests). Add `ts-rs` / `orkestr-domain` to the domain crate if missing.
3. **Module crate** `crates/modules/<id>`: `Cargo.toml` (deps: `orkestr-core`,
   the domain crate, `orkestr-protocol`, whatever the handlers use), `src/lib.rs`
   (`pub const ID`, `struct <Id>Module`, `impl Module`, `fn linked()`),
   `src/methods/`, `src/rpc/` (the moved handlers). In the handlers:
   `super::{RpcContext, RpcRouter}` → `orkestr_core::rpc::…`,
   `crate::error::*` → `orkestr_core::error::*`, `ctx.services.<field>` →
   `require_service::<T>(&ctx.services, crate::ID)?` (pick a helper name that
   does not clash with local variables — `voice` did).
4. **Core.** Remove the `Services` field(s), the construction in `lib.rs`,
   the lifecycle arms, the emergency / shutdown code (now trait hooks), the
   `pub mod` lines in `rpc/mod.rs` + their `router.register(...)`, and the
   domain crate from `crates/core/Cargo.toml`. Core code that still needs
   something of the module: read its persisted data as plain JSON (see
   `remote/push.rs::quiet_hours`), or let the module install a hook / publish
   a service the core finds by type. Generic helpers both sides need go to
   the core (`orkestr_core::oneshot::manager_complete`).
5. **App.** Add the crate to `crates/app/Cargo.toml` and to
   `builtin_modules()` (catalogue order — a test checks it).
6. **Tests.** Move `crates/core/tests/<area>_rpc.rs` to
   `crates/modules/<id>/tests/` and start the core with
   `orkestr_core::start_with(config, vec![<Id>Module::linked()])`. Core
   tests that only need "some module running" use a probe module (see
   `crates/core/tests/modules_rpc.rs::VoiceProbe`).
7. **Scripts / docs**: `scripts/gen-protocol.mjs` (`exportCrates`), this file.
8. **Checks** (one cargo command at a time, `-j 6`):
   `cargo tree -p orkestr-core -e normal | grep orkestr-<domain>` (empty),
   `cargo check -j 6 --workspace`, `cargo test -j 6 -p orkestr-mod-<id>`,
   `-p orkestr-app` (router ⇔ policies, catalogue areas, export),
   `-p orkestr-protocol`, `-p orkestr-core` (by test binaries),
   clippy `-D warnings` + `cargo fmt` for the touched crates,
   `cargo check -j 6 -p orkestr-desktop`, `npm run gen:protocol` +
   `git status packages/protocol/src/generated`.

## Pitfalls (learned on voice / computer)

* **Domain crates use the protocol types.** `orkestr-voice` / `orkestr-computer`
  return `orkestr_protocol::methods::*` types directly, so the types cannot go
  into the module crate (cycle) — they went into the domain crates. Event
  payloads cannot leave the protocol at all.
* **Cross-module code.** Jarvis lives in `voice` but uses the computer
  crate's dialog bank and decorates cursor phrases: `mod-voice` depends on
  the *domain* crate `orkestr-computer`, never on `mod-computer`; the cursor
  phrase hook is installed via `ctx.service::<CursorService>()` in `start`
  and in `on_module_started("computer")`.
* **Capabilities of other modules.** Cursor mode uses the Claude Code /
  Codex CLIs: done through capability traits in the core
  (`orkestr_core::agent_engines`, see below), never by linking another module
  crate.
* **Test bins.** `CARGO_BIN_EXE_<name>` exists only for integration tests of
  the package that declares the bin: `orkestr-fake-claude` / `orkestr-fake-codex`
  live in the Claude Code / Codex module crates with their tests.
* **Migrations.** Pending migrations are applied in list order, and a
  database with applied migrations unknown to the binary is refused. Module
  migrations come after the core's (`migrations::all_with`). Moving a
  module's migrations out of `migrations::all()` changes their order for
  fresh databases only (fine unless they reference tables of later lists).
  Tools that compare migration ids must use `orkestr_app::migration_ids()`
  (the desktop's update check does).
* **Static routers.** `build_router()` knows only the core's methods; code
  that dispatches arbitrary methods (the detective's monitor / deploy reads,
  plugin `RpcRead` host calls) takes the boot router from
  `ModuleCtx::router()` (core + every linked module) in `start`.
* **Gate before lookup.** `RpcRouter::dispatch` answers `module_disabled` for
  any method of a disabled catalogue module, even when its crate is not
  linked (core-only test builds).
* **Restart semantics.** A module crate recreates its services on every
  start; a module that cannot (one-shot wiring) returns
  `restartable() = false` and/or `ModuleStop::NeedsRestart`.
* **Line endings.** Several shared files are CRLF in the working tree; edit
  them with tools that keep the line endings.

## Measured effect (debug, `-j 6`, this machine, 2026-12-01)

`cargo build -j 6 -p orkestr-app --bin orkestrd` after a small code edit:

| edited file | recompiled crates | time |
|---|---|---|
| `crates/modules/voice/src/rpc/voice.rs` | `orkestr-mod-voice`, `orkestr-app` | 8–19 s |
| `crates/modules/computer/src/rpc/cursor.rs` (touch) | `orkestr-mod-computer`, `orkestr-app` | 14 s |
| `crates/core/src/oneshot.rs` | `orkestr-core`, both module crates, `orkestr-app` | 19–25 s |

Before stage 3 the same voice edit recompiled `orkestr-core` (and with it
everything that depends on the core: the desktop crate, the gateway, …).
Incremental compilation makes the core rebuild cheap for tiny edits; the
gap grows with the size of the edit and with the number of moved modules.

## Notes from moving deploy, monitor, detective, plugins, marketplace, dashboards

* **Wire types** (2.0: stayed in the protocol; 2.1: moved). The domain
  crates share them along their dependency line — `orkestr-detective` reads
  deploy and monitor types, `orkestr-plugins` deploy types,
  `orkestr-marketplace` plugin types — so they live in the domain crates'
  `api` modules (`orkestr_deploy::api`, `orkestr_monitor::api`, …) and those
  crates depend on each other as before (`orkestr-mod-detective` gained
  `orkestr-deploy` / `orkestr-monitor`). Only event payloads, `widgets.*`
  (core catalogue) and `DeployLogsResult` (`orkestr-monitor` does not link
  `orkestr-deploy`) stay in the protocol; see the table above.
* **Shared trust chain → `orkestr-trust`.** The core keeps the external
  module host, which needs the publisher trust store; that store, the
  signatures and the safe archive code moved from `orkestr-plugins` into the
  small crate `orkestr-trust` (re-exported by `orkestr-plugins` under the old
  paths), so `orkestr-core` no longer links the wasm plugin host
  (`wasmtime`) nor `orkestr-deploy` through it. The historic migration
  `plugins_0001_init` (plugin tables **and** `plugins_trusted_keys`) moved with
  it and stays in the core's list at its old place — the `plugins` module has
  no migrations of its own.
* **Shared catalogue → core.** The widget catalogue (`orkestr_core::widgets`:
  built-ins, binding allowlist, bundles, CSP) serves both `plugins`
  (`widgets.*`) and `dashboards` (`dashboards.save` validation). Plugin
  widgets come from the `PluginWidgets` source the running `plugins` module
  publishes in the service map; without it only the built-ins exist.
* **Cross-module services by type, looked up late.** `monitor` reads
  deployment logs through `services.module_service::<DeployService>()` on
  every poll; `plugins` registers its deployment providers on the deploy
  service in `start` and again in `on_module_started("deploy")` (a restarted
  deploy module has a new service); `marketplace` installs plugins into the
  `PluginService` of the `plugins` module (`conflict {module: "plugins"}` when
  it is not running) and external modules through the core's
  `services.external_modules`. Test-only links between module crates are
  dev-dependencies (`orkestr-mod-marketplace` → `orkestr-mod-plugins`).
* **No more `restartRequired` for them.** Each recreates its service in
  `start`: `monitor` (fresh loops; the resource sampler reads only machine
  totals — `NodeMonitor::sample_totals`, no per-process scan),
  `detective` (fresh service, ports re-installed, interrupted incidents
  recovered; **disabling the module cancels every open investigation** —
  stage `Cancelled`, reason "the detective module was disabled", child agent,
  test runs and approvals stopped — while a daemon shutdown keeps them
  resumable), `plugins` (on `stop` the
  running calls are interrupted without touching the plugins' persisted state
  — `PluginService::stop_calls`, unlike the kill switch — the agent tools are
  removed on the fly with `AgentRuntime::clear_external_tools`, the deploy
  adapters with `PluginService::detach_deploy`).
* **Core tests that need "some module"** (`modules_rpc.rs`,
  `external_modules_rpc.rs`) use `dashboards` / `monitor` only for the
  selection and the gate; in a core-only build an enabled but unlinked module
  reports `failed`.

## Notes from moving claudeCode, codex, vscode, editorExtensions, architecture, benchmarks

| module (catalogue id) | crate (`crates/modules/…`) | areas | domain crate | wire types |
|---|---|---|---|---|
| `claudeCode` | `claude-code` (`orkestr-mod-claude-code`) | `claudeCode`, `claudeEngine` | — (sessions: `orkestr-providers`, core) | protocol |
| `codex` | `codex` (`orkestr-mod-codex`) | `codex`, `engines` | — (app-server hub: `orkestr-providers`, core) | protocol |
| `vscode` | `vscode` (`orkestr-mod-vscode`) | `vscode` | `orkestr-vscode-host` | protocol |
| `editorExtensions` | `editor-extensions` (`orkestr-mod-editor-extensions`) | `extensions`, `lsp` | `orkestr-extensions` | protocol |
| `architecture` | `architecture` (`orkestr-mod-architecture`) | `architecture` | `orkestr-insight` (stays a core dependency: `replay.*`) | protocol |
| `benchmarks` | `benchmarks` (`orkestr-mod-benchmarks`) | `benchmarks` | — (records: `orkestr-cost`, core) | protocol |

Crate folders use kebab-case (`claude-code`, `editor-extensions`); the
catalogue id stays camelCase (`ID` in each crate).

* **Capabilities instead of fields.** `Services::{claude, codex, vscode,
  extensions, lsp, architecture, benchmarks}` are gone; each module creates
  its service in `start` and publishes it in the service map. Claude Code and
  Codex are also published as engines for other modules
  (`orkestr_core::agent_engines`: `ClaudeEngine` / `CodexEngine` behind
  `ClaudeEngineHandle` / `CodexEngineHandle`, found with
  `agent_engines::claude(&services)` / `codex(…)`). Users: the parallel
  engines of `codex` (`engines.*` read Claude Code's status, provider and plan
  usage) and cursor mode of `computer` (`cursor_models.rs`: a missing engine is
  listed as unavailable with the detail `moduleOff:<id>`, localized by the UI).
  `agent_engines` also holds what both CLIs share without a module dependency:
  the `engines.json` file (`claudeEngine.setModel` keeps the engines' Claude
  model in step), `promote`, the role constants and the Dangerous Action Guard
  assessment of CLI tool requests (`assess_tool`, `tool_capability`).
* **Cross-module data by type.** Claude Code finds the native Claude Code
  extension through the enabled editor extensions (`ExtensionService` of
  `editorExtensions`, by type — none while that module is off) and the VS
  Code server's extensions folder by path (`<data_dir>/vscode-server/extensions`;
  the `vscode` module need not run).
* **New project hooks of `Module`.** `stop_project` (`emergency.stopProject`,
  `projects.delete {stopWork}`), `project_work` (live work that blocks
  `projects.delete`: `claudeSessions`, `codexSessions`) and
  `on_project_deleted` (language servers). `ModuleCtx::auto_register()`
  passes `CoreConfig::claude_auto_register` (provider auto-registration, the
  Codex sign-in browser).
* **Bridges die with the module.** The Claude Code / Codex / LSP event
  bridges used to be spawned once and kept (the services lived forever); now
  each start creates a fresh channel + service and spawns the bridge with the
  module token (`ModuleCtx::spawn`). Codex stays lazy: the module's start
  never runs the app-server (`the_app_server_starts_on_use_and_stops_when_idle`
  moved with `codex_rpc.rs`).
* **Kept in the core — context-index invalidation.** The benchmark collector
  also invalidated the Context Optimizer's file-index cache on `FileChanged`;
  that is core work (the agent runtime and `context.*` read the cache), so it
  is now `orkestr_core::context_index` (an in-process bus listener) and the
  `benchmarks` crate only collects benchmarks and feeds the router's history
  (`ProviderRegistry::clear_stats_source` on stop).
* **Kept in the core — `orkestr-insight` and its migrations.** Execution
  replay (`replay.*`, core) lives in the same crate as the Architecture Map,
  so the crate and its migrations (architecture tables included) stay in the
  core; `insight_to_rpc` moved to `orkestr_core::rpc::replay`.
* **Migrations.** `orkestr_extensions::extensions_migrations()` moved to
  `EditorExtensionsModule::migrations()` (fresh databases apply them after the
  core's list; existing ones already have them).
* **Test binaries.** `orkestr-fake-claude` / `orkestr-fake-codex` moved into
  `orkestr-mod-claude-code` / `orkestr-mod-codex` with their tests.
* **Tests that touched two modules** read files instead of linking the other
  crate (`claude_engine_rpc.rs` checks `engines.json` instead of calling
  `engines.status`); the core's `modules_rpc.rs` links an `ArchitectureProbe`.

## Notes from moving remote, sync, cluster

* **Crates.** `crates/remote` (`orkestr-remote`, new engine crate: tunnel,
  `e2e-v1`, device registry, pairing, step-up, CIK, gateway / E2E client,
  rate limiter, test vectors in `src/testdata`), `crates/modules/remote`
  (`remote.*`, `devices.*`, `push.*` + the Web Push loop and RFC 8291 code,
  `native-push-vector.json`), `crates/modules/sync` (`sync.*`, the sync
  engine is opened only while the module runs), `crates/modules/cluster`
  (`node.*`, `jobs.*`, `nodes.enroll|revoke|drain|setPolicy`,
  `models.distribute`, `node.blob*|modelInstall`, the whole former
  `core/src/nodes/*`, its migration `core_0601_nodes`). `cargo tree -p
  orkestr-core` lists neither `orkestr-sync` nor `orkestr-remote`;
  `orkestr-node` stays (local `NodeMonitor`, model store).
* **What stays in the core.** Every remote call still passes the core's
  router: `Principal::Remote` (`RemotePrincipal` now lives in
  `orkestr_protocol::methods::remote` so the engine builds it without the
  core), `remote::authz` (policies, roles, project scope, remote terminal,
  step-up decision, topic / event filters) and the audit record of every
  remote decision (`remote::audit_call`). The device registry's rate limits
  and step-up challenges come from the module through
  `orkestr_core::remote::RemoteGate` (published as `RemoteAccess`); without it
  every remote call is refused with `module_disabled {module: "remote"}` —
  and without the module there is no tunnel. The tunnel runs the core's
  connection logic per stream (`ModuleCtx::remote_session_runner`).
* **One engine per core.** `RemoteModule` attaches its `RemoteService` once
  (with `ModuleCtx::core_token`) and suspends / resumes it on stop / start,
  so pairings survive a module restart and `cluster` keeps a valid handle.
* **Cross-module lookups by type**: `sync` reads the gateway credentials
  from `module_service::<orkestr_remote::RemoteService>()`, `cluster` takes
  the CIK from it at start (it requires `remote`, so it starts after it).
* **Split areas.** `nodes.list|info|resources|power` and `models.list|import`
  are core. `nodes.list` (and the monitor) lists every node through
  `orkestr_core::nodes::snapshots`: the cluster's `NodeDirectory` while it
  runs, else this node alone. The model store helpers (`blob_store`,
  `model_store`, `set_link_provider`, `link_provider`) stay in
  `orkestr_core::rpc::models` for the cluster's handlers.
* **Markers and types.** 2.1 moved the `remote.*` / `devices.*` markers and
  types to `orkestr_remote::api`, `push.*` to `orkestr_mod_remote::api`,
  `sync.*` to `orkestr_mod_sync::api` and `jobs.*` (markers + the method
  params / results) to `orkestr_mod_cluster::api::jobs`. What stays: the
  tunnel frames and `PushTransport` (the gateway does not link the remote
  engine), `RemotePrincipal` (core authorization), the job / node types
  `orkestr-task-engine` and `orkestr-node` use, and the `nodes.*` / `node.*`
  markers (`orkestr-node` calls `node.blob*` through them). The module crates
  own the routing and the policies (`methods.rs`, policy tests moved there);
  the registry / `policy.rs` entries are gone.
* **Tests.** `sync_rpc` → `crates/modules/sync/tests`; `jobs_rpc`,
  `models_rpc`, `nodes_jobs`, `nodes_wiring` → `crates/modules/cluster/tests`
  (`start_with(config, [remote, cluster])`, `build_router_with`); the gateway
  E2E tests start `orkestr_app::start` and use `orkestr_remote::client`.

## Fast start: modules boot in the background

`lifecycle::boot` marks the enabled modules `starting` (`ModuleState::Starting`,
shown in `modules.list` and the Modules settings), takes the
`modules.setEnabled` lock and returns; the server starts serving at once.
A background task starts the modules **concurrently**, each one after the
modules it `requires` (dependents wait for their requirements' start to
finish, whatever its outcome), then marks the registry booted and publishes
`ModulesChanged`.

* A call of a module that is still starting **waits** for it in the
  dispatcher (`ModuleRegistry::wait_started`, at most 60 s, then `conflict`
  with `{module, reason: "starting"}`) — callers need no new error handling.
* Cross-module notifications stay complete with concurrent starts: "module
  up" + `on_module_started` run under one lock, and a module that finished
  starting also hears about the modules that came up while it started
  (keep `on_module_started` idempotent).
* `CoreConfig::wait_for_modules` (`true` in `with_data_dir` / `for_tests`)
  keeps tests deterministic: `start` returns after every module started.
  The product (`CoreConfig::default`) returns as soon as the core serves;
  `CoreHandle::modules_ready(timeout)` waits for the boot.
* Shutdown waits (≤ 15 s) for module starts still running before stopping
  modules.
* Test: `crates/core/tests/modules_boot.rs` (a module with a 3 s start: the
  core answers `/health` and core methods at once, the module is `starting`,
  its method waits and succeeds; `sync` starts after `remote`).
* Hosts must not reach into module services right after `start`: the
  desktop shell only uses the core (`Services` for *Stop All AI*, shutdown)
  and talks to modules over RPC, which waits for a starting module.
* Also off the startup path: the first-start probe for a local Ollama
  (`ProviderRegistry::detect_ollama_on_first_start`, run by the provider
  health loop; a closed port costs ~1.2 s on Windows).

## Measured idle footprint (debug `orkestrd`, `scripts/perf/measure-idle.ps1`)

| | 1.5.0 | 2.0, default modules | 2.0, core only (`ORKESTR_MODULES=core`) |
|---|---|---|---|
| process tree working set | 261 MB | ~58 MB | ~50 MB |
| child processes | 5 (Codex app-server chain) | 1 (console host) | 1 |
| CPU per idle minute | 0.61 s | 0.03–0.08 s | ~0–0.02 s |
| handles | ~510 | ~335 | ~325 |
| ready (`/health`, first start) | 2.95 s | 1.1–1.45 s (modules boot in the background) | 1.1 s |

Figures of the final check: `ADR-0058` (*As built*).
