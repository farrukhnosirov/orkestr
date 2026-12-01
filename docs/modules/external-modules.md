# External modules (draft)

> Status: **draft, Orkestr 2.0 stage 4.** The package format, manifest,
> signing, install store, process supervisor, scoped tokens, SDK and the
> desktop iframe host exist (`crates/module-host`, `packages/module-sdk`,
> `apps/desktop/src/features/moduleHost`). The core RPC wiring
> (`modules.install`, `modules.invoke`, token-authenticated module
> connections) lands in the next wave; this page marks those parts as
> *planned*.

An **external module** is a third-party extension of Orkestr with:

- an optional **backend**: a native process in any language (Node.js in the
  SDK), started and supervised by the core, talking to the same WebSocket RPC
  as the app with a token limited to the module's permissions;
- an optional **UI**: HTML pages shown in an isolated iframe (panels,
  settings sections), talking to Orkestr only through a `postMessage` bridge;
- **contribution points**: panels, palette commands, settings sections,
  status bar items, voice commands and menu items.

Plugins (wasm, ADR-0034) and VS Code extensions stay as they are; modules
are the way to add whole features with their own UI.

## Package layout (`.orkm`)

A `.orkm` file is a zip with the same container rules as `.orkp` plugin
packages (`orkestr_plugins::package`):

```text
orkestr-module.json   manifest (required)
signature.json        ed25519 publisher signature (required unless dev mode)
ui/                   UI files; every UI `entry` is relative to this folder
backend/ ...          anything the backend needs (bundled code, binaries)
```

Unpacking is done in memory with zip-slip / link / device-name /
duplicate / zip-bomb guards (max 64 MiB unpacked, 32 MiB per file, 2048
entries). Bundle your code: there is no `npm install` at install time.

Build one with `node scripts/modules/pack.mjs <module-dir>` (see
`examples/modules/hello-module`).

## Manifest (`orkestr-module.json`)

```json
{
  "id": "acme.hello",
  "name": "Hello",
  "version": "1.0.0",
  "publisher": "Acme",
  "description": "What it does",
  "abi": 1,
  "orkestr": ">=2.0.0",
  "backend": { "command": "node", "args": ["backend/main.mjs"], "memoryMb": 256 },
  "ui": { "entry": "index.html" },
  "permissions": [
    { "capability": "backend", "reason": "Runs a Node.js helper" },
    { "capability": "rpcRead", "scope": "projects.list", "reason": "Shows your projects" },
    { "capability": "rpcWrite", "scope": "layouts.*", "reason": "Saves a layout" },
    { "capability": "events", "scope": "TaskStatusChanged", "reason": "Live counters" },
    { "capability": "notifications", "reason": "Greeting toast" }
  ],
  "contributes": {
    "panels": [{ "id": "main", "title": { "en": "Hello", "ru": "Привет" }, "icon": "hand" }],
    "commands": [
      { "id": "open", "title": "Open Hello", "panel": "main" },
      { "id": "greet", "title": { "en": "Greet", "ru": "Поприветствовать" } }
    ],
    "settings": [{ "id": "general", "title": "Hello", "entry": "settings.html" }],
    "statusBar": [{ "id": "hello", "text": "Hello", "command": "open", "alignment": "right" }],
    "voiceCommands": [{ "phrases": ["say hello", "скажи привет"], "command": "greet" }],
    "menus": [{ "location": "tools", "command": "open" }]
  },
  "requires": []
}
```

Validation is strict (`orkestr_module_host::manifest::validate`); unknown
fields are refused. Highlights:

| Field | Rule |
|---|---|
| `id` | `publisher.name`: lowercase ASCII, digits, `-`, 2–8 dot-separated parts (built-in module ids never contain a dot) |
| `version` | semver; updates may not downgrade |
| `abi` | `1` |
| `orkestr` | optional semver requirement on the app version |
| `backend.command` | a program name looked up on `PATH` (`node`, `python`) or a path inside the package (`bin/server.exe`); never absolute, never a shell line; `args` are passed as a vector |
| `backend.memoryMb` | 16–4096, default 512: memory cap of the whole process tree (Windows Job Object) |
| `ui.entry`, `panels[].entry`, `settings[].entry` | `.html` files under `ui/`, must exist in the package |
| titles / texts | a string or `{ "en": "...", "ru": "..." }` (English is the fallback) |
| contribution ids | `^[a-z][a-zA-Z0-9-]{0,63}$`, unique per kind |
| `commands[].panel` | opens that panel; a command without `panel` is sent to the backend as `command:<id>` (so it needs a backend) |
| `statusBar[].command`, `voiceCommands[].command`, `menus[].command` | must name a declared command |
| `menus[].location` | `tools`, `view`, `help`, `panelContext` |
| `requires` | module ids (built-in like `monitor`, or external) that must be enabled |

In the app, contribution ids are namespaced: panel `module:<id>/<panelId>`,
command `module:<id>/<commandId>`.

## Permissions

The user sees every permission with its `reason` before installing; the
install call carries the sha256 of the exact package they accepted.

| Capability | Scope | Grants |
|---|---|---|
| `rpcRead` | `area.method` or `area.*` | Read-class methods only (Viewer role, Read rate class) |
| `rpcWrite` | `area.method` or `area.*` | methods of any class |
| `events` | event kind (`TaskStatusChanged`) or `*` | delivery of those core events |
| `notifications` | — | in-app notifications |
| `backend` | — | running a native process (required iff `backend` is set) |

Never available to modules, whatever the manifest says: the areas
`modules`, `secrets`, `permissions`, `approvals`, `remote`, `devices`, `push`,
`sync`, `plugins`, `marketplace`, `extensions`, `node`, `nodes`, `auth`, and
every method that is local-only, admin-only, coordinator-only or needs
step-up in `orkestr_protocol::policy`. Unknown methods are refused (fail
closed). A global `*` scope is not accepted.

**The backend is native code running with the user's rights.** Permissions
limit what it can do *through Orkestr*; they do not sandbox the process
(files, network). That is why `backend` is an explicit permission and why
packages must be signed by a trusted publisher.

## Signing and trust

`signature.json` = `{ keyId, publicKey, signature }`: ed25519 over
`"orkestr-package-signature-v1\n" + contentDigest`, where `contentDigest` is
sha256 over `"orkestr-plugin-content-v1\n"` and one `"<path>\n<sha256>\n"`
line per file (sorted, `signature.json` excluded). This is the plugin scheme,
and the trust store is shared with plugins and the marketplace
(`ORKESTR_PLUGINS_TRUSTED_KEYS`, trusted keys in settings).

- A signature that does not match the content is always refused.
- Unsigned packages and unknown keys install only in dev mode
  (`ORKESTR_MODULES_DEV=1`).
- An update signed by a different key than a trusted install is refused
  unless the new key is trusted too.

## Lifecycle

Installed files live under `<data_dir>/modules/<id>/`:

```text
pkg/      package files, replaced atomically on update
pkg/ui/   served to the iframe on the `orkestr-module` scheme
data/     the module's own data (ORKESTR_MODULE_DATA_DIR); kept across updates, removed on uninstall
```

- **Install / update** (planned RPC `modules.inspect` + `modules.install`):
  a new module starts **disabled**; an update keeps the enabled flag and
  restarts the backend.
- **Enable**: starts the backend (and clears a quarantine).
- **Backend process**: started with working directory `pkg/`, without a
  console window, with the core's environment minus every `ORKESTR_*`
  variable, plus:
  - `ORKESTR_MODULE_URL` — the core WebSocket RPC URL;
  - `ORKESTR_MODULE_TOKEN` — a fresh scoped token (new on every start,
    revoked when the process stops; never written to disk);
  - `ORKESTR_MODULE_ID`, `ORKESTR_MODULE_DATA_DIR`.
- **Crash**: restarted after 1 s, 2 s, 4 s… (max 30 s). A run of at least
  60 s resets the count. **Three failures in a row** (exit or start error)
  → **quarantine**: the backend stays stopped until the user enables the
  module again.
- **Stop / disable / uninstall / shutdown**: the whole process tree is
  killed (Job Object on Windows, process group elsewhere). A backend must
  tolerate being killed at any moment.
- **Limits**: Windows applies `backend.memoryMb` to the whole tree.

## UI and the bridge

Module pages are served from `orkestr-module` (`http://orkestr-module.localhost/<id>/…`
on Windows) and shown in `<iframe sandbox="allow-scripts">` — never
`allow-same-origin`, so the page has an opaque origin: no Tauri IPC, no app
storage, no access to the app DOM. Each response carries a per-module CSP:

```text
default-src 'none'; script-src <module base>; style-src <module base> 'unsafe-inline';
img-src <module base> data: blob:; font-src <module base> data:; connect-src 'none';
frame-src 'none'; worker-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none';
sandbox allow-scripts
```

No inline scripts and no network: put code in files (classic scripts or an
IIFE bundle; the pack script builds one) and get data through the bridge.

```ts
import { connectModuleUi } from "@orkestr/module-sdk/ui";

const ork = await connectModuleUi();            // waits for the host's init
ork.locale;                                     // "en" | "ru" | …
const { projects } = await ork.call("projects.list", {});   // needs rpcRead projects.list
const off = await ork.subscribe(["TaskStatusChanged"], (kind, payload) => {});
const reply = await ork.invoke("greet", { name: "Ada" });   // own backend handler
await ork.notify("Done");                      // needs notifications
ork.onThemeChange((tokens, scheme) => {});
```

The host checks every message: it must come from that iframe's window with
the opaque origin `"null"` and carry `ork: "module/1"`; `call` is refused
unless the manifest permissions allow the method (same rules as above);
events are forwarded only for granted kinds; requests time out (30 s in the
page, 60 s in the host) and are rate limited.

**Theme.** The host sends the design tokens as CSS variables `--ok-*`
(`--ok-color-bg`, `--ok-color-text`, `--ok-color-accent`, `--ok-font-sans`,
…) and `color-scheme` / `data-theme` on `<html>`, on load and on every theme
change; the language goes to `<html lang>`.

## Backend SDK (Node.js)

```js
import { connectModuleBackend } from "@orkestr/module-sdk/backend";

const mod = await connectModuleBackend();         // reads ORKESTR_MODULE_* env
mod.handle("greet", ({ name }) => `Hello, ${name}!`);
mod.handle("command:greet", async () => { await mod.log("info", "greeted"); });
const { projects } = await mod.client.call("projects.list", {});
```

`mod.client` is the regular typed `@orkestr/client`; the core checks every
call against the module token (`orkestr_module_host::TokenRegistry::authorize`).

Planned core contract (next wave): the UI's `invoke` becomes
`modules.invoke { moduleId, method, params }`; the core delivers it only to
the connections authenticated with that module's token as a `ModuleInvoke`
event `{ moduleId, requestId, method, params }`, and takes the answer through
`modules.respond { requestId, result | error }`. `modules.log` writes to the
module log. Module connections may always call these self-service methods
(`modules.respond`, `modules.log`, `modules.emit`, `modules.status`).

## Writing a module

1. Copy `examples/modules/hello-module`.
2. Edit `orkestr-module.json` (id, permissions you really need, contributions).
3. Write the backend (`src/backend.mjs`) and pages (`ui/*.html` + `src/panel.mjs`).
4. `node scripts/modules/pack.mjs <dir>` → `dist/<id>-<version>.orkm`
   (signed with a development key created on first run).
5. Install it in Orkestr with `ORKESTR_MODULES_DEV=1`, or trust the printed
   public key.

## Кратко по-русски

**Внешний модуль** — стороннее расширение Orkestr: необязательный
**бэкенд** (отдельный процесс на любом языке, ядро запускает и следит за ним)
и необязательный **UI** (HTML-страницы в изолированном iframe), плюс точки
расширения: панели, команды палитры, разделы настроек, строка состояния,
голосовые команды, пункты меню.

- **Пакет `.orkm`** — zip с `orkestr-module.json`, `signature.json` и файлами
  (`ui/` — страницы). Формат, защита распаковки и подпись — как у плагинов
  `.orkp`; доверенные ключи общие с плагинами и маркетплейсом. Без подписи или
  с неизвестным ключом — только в режиме разработки `ORKESTR_MODULES_DEV=1`.
- **Права** (`permissions`) показываются пользователю при установке:
  `rpcRead`/`rpcWrite` (шаблон `область.метод` или `область.*`), `events`,
  `notifications`, `backend`. Области `modules`, `secrets`, `permissions`,
  `approvals`, `remote`, `plugins`, `marketplace` и др., а также локальные,
  админские и требующие подтверждения методы модулям недоступны никогда.
  **Бэкенд — нативный код с правами пользователя**: права ограничивают только
  доступ через Orkestr.
- **Жизненный цикл**: новый модуль ставится выключенным; включение запускает
  бэкенд с переменными `ORKESTR_MODULE_URL`, `ORKESTR_MODULE_TOKEN` (новый
  токен с областью при каждом запуске), `ORKESTR_MODULE_ID`,
  `ORKESTR_MODULE_DATA_DIR`. Падение → перезапуск с задержкой 1, 2, 4… с;
  **три падения подряд → карантин** до повторного включения пользователем.
  Остановка убивает всё дерево процессов (Job Object в Windows, там же лимит
  памяти `backend.memoryMb`).
- **UI**: iframe `sandbox="allow-scripts"` без `allow-same-origin`, схема
  `orkestr-module`, строгая CSP (скрипты только из файлов модуля, без сети).
  Связь — только мост `postMessage` (`@orkestr/module-sdk/ui`): каждый вызов
  проверяется по правам модуля; тема приходит CSS-переменными `--ok-*`, язык —
  в `<html lang>`.
- **Сборка**: `node scripts/modules/pack.mjs <папка>`; пример —
  `examples/modules/hello-module`.
