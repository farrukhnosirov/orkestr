# Hello Module — example external module

[Русская версия](README.ru.md)

A minimal Orkestr external module (see `docs/modules/external-modules.md`):

- **backend** — `src/backend.mjs`, a Node.js process using
  `@orkestr/module-sdk/backend`: answers `greet`, `stats` and the
  `command:greet` command;
- **panel** — `ui/index.html` + `src/panel.mjs` (bundled to `ui/panel.js`),
  using `@orkestr/module-sdk/ui`: lists your projects through the permitted
  `projects.list`, calls the backend, counts `TaskStatusChanged` events;
- **settings section** — `ui/settings.html`;
- **contributions** — a panel, two palette commands, a status bar item, a
  voice command and a Tools menu item (`orkestr-module.json`).

This folder is not an npm workspace member.

## Build

From the repository root (Node.js 22+; uses `rolldown`, installed with Vite):

```sh
node scripts/modules/pack.mjs examples/modules/hello-module
# or: cd examples/modules/hello-module && npm run pack
```

The result is `dist/orkestr-examples.hello-0.1.0.orkm`, signed with a
development key created on the first run in `.orkestr-dev-key.json` (git
ignores it; never publish it). `--unsigned` builds an unsigned package,
`--key <file>` signs with another key (`{ "seed": "<32 bytes base64>" }`).

## Install (development)

Start Orkestr with `ORKESTR_MODULES_DEV=1` to accept the development key (or
trust the printed public key, e.g. `ORKESTR_PLUGINS_TRUSTED_KEYS=<key>`),
then install the `.orkm` in Settings → Modules, accept the permissions and
enable the module. The backend needs `node` on `PATH`.

## Files

| Path | Role |
|---|---|
| `orkestr-module.json` | manifest: id, permissions, contributions, backend |
| `orkestr-module.build.json` | what `pack.mjs` bundles and copies |
| `src/backend.mjs` | backend (bundled to `backend/main.mjs`) |
| `src/panel.mjs` | page script (bundled to `ui/panel.js`, IIFE) |
| `ui/` | pages and styles (theme via `--ok-*` CSS variables) |
