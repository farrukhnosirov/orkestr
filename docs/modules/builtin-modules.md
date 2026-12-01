# Built-in modules as separate crates (Orkestr 2.0, stage 3)

> Status: **stage 3 in progress.** The module API, the build crate
> `orkestr-app` and the first two module crates (`voice`, `computer`) exist.
> The other optional modules still live in `crates/core` and move by the
> recipe below.

Goal: **editing an optional module rebuilds only its crate, `orkestr-app`
and the final link — never `orkestr-core`.** The core no longer depends on
the domain crates of moved modules (`cargo tree -p orkestr-core` must not
list them).

## Layout

```text
crates/core            orkestr-core     always-on core + module API (no optional domain crates)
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
  / stops through the trait; modules still in the core use the old `match`.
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
  for `orkestr-protocol`, `orkestr-voice`, `orkestr-computer`, `orkestr-app`)
  — or those cargo commands by hand. Add the crate that owns a moved
  module's types to `exportCrates` in `scripts/gen-protocol.mjs`.
* Check: `git status packages/protocol/src/generated` — moved types must not
  change; `methods.ts` only changes order (module methods come last, in
  `builtin_modules()` order).

## Recipe: move area(s) X of module `<id>` out of the core

1. **Inventory.** `grep -rn "services\.<field>\|rpc::<area>\|orkestr_<domain>" crates/core apps/desktop/src-tauri crates/gateway`.
   List: `rpc/<area>.rs`, the service construction in `lib.rs`, the
   `Services` field(s), the lifecycle arms (`start_module` / `stop_module`),
   emergency (`rpc/emergency.rs`), shutdown (`CoreHandle::shutdown_inner`),
   recovery hooks, migrations in `migrations::all()`, `crates/core/tests/<area>_rpc.rs`,
   other core code that reads the service (these need a hook or a typed lookup).
2. **Wire types.** `crates/protocol/src/methods/<area>.rs`:
   * types used by `EventKind` (event payloads) and their dependencies **stay**
     in the protocol file (trim it to them);
   * types used by the domain crate move into the domain crate
     (`crates/<domain>/src/api.rs` or `api/<area>.rs`, `pub use` the event
     types back from the protocol); if the domain crate does not use them,
     they may go into the module crate instead;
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
* **Modules still in the core used by a moved module** (cursor mode uses
  Claude Code / Codex CLIs through `s.claude`, `orkestr_core::codex::status`).
  When `claudeCode` / `codex` move, give them a capability trait in a shared
  crate (or the core) published through the service map, and switch
  `mod-computer/src/cursor_models.rs` to it.
* **Test bins.** `CARGO_BIN_EXE_<name>` exists only for integration tests of
  the package that declares the bin: `orkestr-fake-claude` / `orkestr-fake-codex`
  stay in `crates/core` until the Claude Code / Codex modules (and their
  tests) move — then they move into those module crates.
* **Migrations.** Pending migrations are applied in list order, and a
  database with applied migrations unknown to the binary is refused. Module
  migrations come after the core's (`migrations::all_with`). Moving a
  module's migrations out of `migrations::all()` changes their order for
  fresh databases only (fine unless they reference tables of later lists).
  Tools that compare migration ids must use `orkestr_app::migration_ids()`
  (the desktop's update check does).
* **Static routers.** `rpc/detective.rs` builds a core-only router
  (`build_router()`); code that dispatches arbitrary methods should get the
  boot router (`Boot.router`) instead if it must reach module methods.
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
