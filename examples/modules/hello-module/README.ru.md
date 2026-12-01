# Hello Module — пример внешнего модуля

[English version](README.md)

Минимальный внешний модуль Orkestr (см. `docs/modules/external-modules.md`):

- **бэкенд** — `src/backend.mjs`, процесс Node.js на
  `@orkestr/module-sdk/backend`: отвечает на `greet`, `stats` и команду
  `command:greet`;
- **панель** — `ui/index.html` + `src/panel.mjs` (собирается в
  `ui/panel.js`) на `@orkestr/module-sdk/ui`: показывает ваши проекты через
  разрешённый метод `projects.list`, вызывает бэкенд, считает события
  `TaskStatusChanged`;
- **раздел настроек** — `ui/settings.html`;
- **точки расширения** — панель, две команды палитры, элемент строки
  состояния, голосовая команда и пункт меню «Инструменты»
  (`orkestr-module.json`).

Папка не входит в npm workspaces.

## Сборка

Из корня репозитория (Node.js 22+; используется `rolldown`, он ставится вместе с Vite):

```sh
node scripts/modules/pack.mjs examples/modules/hello-module
# или: cd examples/modules/hello-module && npm run pack
```

Результат — `dist/orkestr-examples.hello-0.1.0.orkm`, подписанный ключом
разработчика, который создаётся при первом запуске в `.orkestr-dev-key.json`
(git его игнорирует; никогда не публикуйте его). `--unsigned` собирает пакет
без подписи, `--key <файл>` подписывает другим ключом
(`{ "seed": "<32 байта base64>" }`).

## Установка (разработка)

Запустите Orkestr с `ORKESTR_MODULES_DEV=1`, чтобы принять ключ разработчика
(или доверьте выведенный открытый ключ, например
`ORKESTR_PLUGINS_TRUSTED_KEYS=<ключ>`), затем установите `.orkm` в
«Настройки → Модули», примите права и включите модуль. Для бэкенда нужен
`node` в `PATH`.

## Файлы

| Путь | Назначение |
|---|---|
| `orkestr-module.json` | манифест: id, права, точки расширения, бэкенд |
| `orkestr-module.build.json` | что собирает и копирует `pack.mjs` |
| `src/backend.mjs` | бэкенд (собирается в `backend/main.mjs`) |
| `src/panel.mjs` | скрипт страниц (собирается в `ui/panel.js`, IIFE) |
| `ui/` | страницы и стили (тема — CSS-переменные `--ok-*`) |
