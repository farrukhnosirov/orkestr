# External modules (draft)

> Status: **Orkestr 2.0 stage 4.** The package format, manifest, signing,
> install store, process supervisor, scoped tokens, SDK, the desktop iframe
> host (`crates/module-host`, `packages/module-sdk`,
> `apps/desktop/src/features/moduleHost`) and the core wiring
> (`crates/core/src/external_modules.rs`: `modules.*` RPC, token-authenticated
> module connections, `ModuleInvoke` channel, marketplace kind `Module`) exist.
> The RPC reference is `docs/api/protocol.md` §8.29.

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

- **Install / update** (`modules.inspect` + `modules.install`, or the
  marketplace, package kind `Module`):
  a new module starts **disabled**; an update keeps the enabled flag and
  restarts the backend (unless a required built-in module is off — see
  *Requirements on built-in modules*).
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
// a declared `contributes.statusBar` item, changed on the fly
await mod.setStatusItem("hello", { text: { en: "Hello ×3", ru: "Привет ×3" }, tooltip: "3 greetings" });
```

`mod.client` is the regular typed `@orkestr/client`; the core checks every
call against the module token (`orkestr_module_host::TokenRegistry::authorize`).

Core contract: the UI's `invoke` is `modules.invoke { moduleId, method,
params }`; the core delivers it only to the connections authenticated with
that module's token as a `ModuleInvoke` event `{ moduleId, requestId, method,
params }` (ephemeral, never replayed) and takes the answer through
`modules.respond { requestId, result | error }` (60 s at most). The UI's
`call` goes through `modules.call { moduleId, method, params }`, which the
core checks against the module's permissions (the bridge's check is only the
first filter). `modules.log` writes to the module log, `modules.emit { name,
payload }` sends a `ModuleEmitted` event to the app (never to other
modules), `modules.status` returns the module's own state and
`modules.statusItem { id, text?, tooltip? }` changes one of its declared
status bar items (text ≤ 120, tooltip ≤ 500 characters, a string or
`{ "en": …, "ru": … }`; `tooltip: ""` removes it). Module connections may
always call these self-service methods (`modules.respond`, `modules.log`,
`modules.emit`, `modules.status`, `modules.statusItem`); `events.replay` is
never available to them, and they receive only the event kinds their
`events` permission grants. Refused calls and every allowed non-read call are
audited.

Live updates for the app (ephemeral, global topic, delivered **only** to
local app connections — never to module connections, even with an
`events: "*"` grant, never to remote devices, never to module pages):

- `ModuleLog { moduleId, lines: [{ stream, line }], dropped }` — new backend
  output and `modules.log` lines, batched by the core (at most one event per
  module every 250 ms, ≤ 200 lines; the rest of a burst is counted in
  `dropped` and stays readable through `modules.logs`). The module log dialog
  appends them as they come.
- `ModuleStatusItem { moduleId, id, text?, tooltip? }` — from
  `modules.statusItem`; the app shows it at once and falls back to the
  manifest texts when the backend stops.

**Requirements on built-in modules.** `requires: ["monitor"]` means the
module runs only while that built-in module is enabled: enabling the
external module is refused while it is off, and turning the built-in module
off asks to switch off its dependents too. If the built-in module is off at
startup anyway (changed in `modules.json`, `ORKESTR_MODULES`), the external
module stays enabled but is not started: `modules.list` reports it as
`failed` with "waiting for disabled module(s): …" and the app shows
"Waiting for a disabled module" with an "Enable …" button. Enabling the
built-in module starts it by itself. The same holds for an **update** of an
enabled module (`modules.install`, marketplace): the old backend stops, the
new version is not started while a required built-in module is off.

While a backend is being started `modules.list` reports the module as
`starting` (like a built-in module during the background boot).

**Emergency stop.** "Stop All AI" (`emergency.stopAll`) stops every backend
and kills its token; the modules stay enabled and **nothing restarts them by
itself**. Their install record carries `stopReason: "emergencyStop"`
(`modules.list`: state `stopped`, error "stopped by the emergency stop"); the
app labels them "Stopped by the emergency stop" with a "Start" button, sends
a notification with "Start", and after `emergency.reset` offers to start them
again. Starting (`modules.start`) or stopping clears the reason.

## In the app

- Contributions appear only while the module is **enabled and running**
  (a UI-only module runs while it is enabled); disabling, stopping, a crash
  quarantine or removal hides all of them at once. A panel that stays in a
  saved layout shows a placeholder with "Enable" / "Start" / "Lift
  quarantine and enable again" instead of the page.
- **Panels** join the dock, the Window Library (category *Ecosystem*,
  searchable by every title language of the manifest) and the palette
  ("Open panel …"). Their dock ids look like `ext_acme_hello__main`
  (layout documents only accept short `[a-zA-Z0-9_-]` ids; long ones are
  hashed).
- **Icons**: `panels[].icon` is a lucide name in kebab-case (`hand`,
  `layout-dashboard`, `bar-chart`, …). A curated set of common icons is
  bundled; any other name falls back to the generic module icon.
- **Commands** join the palette (group = module name); **settings** sections
  sit just before *Settings → Modules*; **status bar** items render left or
  right and run their command on click; **menus** with location `tools` /
  `view` / `help` appear in the title bar's *Modules* menu, `panelContext`
  items in the dock tab's context menu.
- **Voice**: an utterance that is exactly one of `voiceCommands[].phrases`
  (after the wake word, ignoring case and punctuation) runs the command
  before Orkestr's own voice intents.
- **Bridge**: a page's `call` is first checked in the app (manifest
  permissions) and then sent as `modules.call`, where the core runs the
  authoritative grant check; `invoke` goes to `modules.invoke`. A page may
  subscribe to `ModuleEmitted` without an `events` permission and receives
  only its own backend's events; `ModuleInvoke` is never forwarded.
- **Install**: *Settings → Modules → Install from file…* inspects the
  package (`modules.inspect`) and shows the name, publisher, version, signer
  fingerprint, a warning for unsigned / unknown-key packages (installing one
  needs an extra confirmation), the permissions in plain words with the
  publisher's reasons and what the module adds; "Install" sends
  `modules.install` with that preview's `acceptedSha256`. Marketplace
  packages of kind `Module` install disabled and then show the same summary
  with an explicit "Enable".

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
- **Зависимости от встроенных модулей** (`requires: ["monitor"]`): если при
  запуске Orkestr нужный встроенный модуль выключен, внешний не запускается
  («Ждёт выключенный модуль», кнопка «Включить …»); после включения
  встроенного модуля внешний запускается сам. Так же при **обновлении**
  включённого модуля: старый бэкенд останавливается, новая версия не
  запускается, пока нужный встроенный модуль выключен.
- **Аварийная остановка** останавливает все бэкенды; сами они не
  перезапускаются. В разделе «Модули» — подпись «Остановлен аварийной
  остановкой» и кнопка «Запустить», уведомление с кнопкой «Запустить», после
  `emergency.reset` — предложение запустить снова.
- **Журнал и строка состояния на лету**: журнал модуля приходит приложению
  событиями `ModuleLog` (пачками, не чаще 4 раз в секунду на модуль), текст и
  подсказку своего элемента строки состояния бэкенд меняет через
  `modules.statusItem` (`mod.setStatusItem`). Эти события получает только
  локальное приложение — не модули и не удалённые устройства.
- **UI**: iframe `sandbox="allow-scripts"` без `allow-same-origin`, схема
  `orkestr-module`, строгая CSP (скрипты только из файлов модуля, без сети).
  Связь — только мост `postMessage` (`@orkestr/module-sdk/ui`): каждый вызов
  проверяется по правам модуля; тема приходит CSS-переменными `--ok-*`, язык —
  в `<html lang>`.
- **Сборка**: `node scripts/modules/pack.mjs <папка>`; пример —
  `examples/modules/hello-module`.
- **В приложении**: панели (док, Библиотека окон, палитра), команды палитры,
  разделы настроек, строка состояния, меню «Модули» и голосовые фразы
  видны, только пока модуль включён и запущен; открытая панель выключенного
  модуля показывает заглушку. Установка — «Настройки → Модули → Установить
  из файла…»: предпросмотр (издатель, версия, отпечаток ключа, права
  человеческим языком, что модуль добавит), предупреждение для
  неподписанного пакета и явное подтверждение с `acceptedSha256`.
