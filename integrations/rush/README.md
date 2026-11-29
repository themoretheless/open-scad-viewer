# RushGraph & OpenSCAD Viewer — интеграция с агентами (MCP, Code Mode, OpenCLI)

Пакет предоставляет **три согласованных контура** поверх единого Rust/WASM геометрического ядра (OpenSCAD, Rush, точный NURBS/B-rep, Direct Modeler, обмен STEP AP242 / IGES, чертежи, CAM, CAE и двусторонний мост с браузерным редактором):

1. **Классический MCP (`rush`)** — прямой доступ ко всем 65+ типизированным инструментам (`openscad_*`, `rush_*`, `direct_*`, `brep_*`, `cad_*`, `cam_*`, `cae_*`, `editor_*`), ресурсам и промптам; поддерживает фильтрацию доменов через `--profiles` (включая пресеты `modeling`, `manufacturing`, `cad`).
2. **Зрелый Code Mode (`rush-codemode`)** — компактный контур из **2 мета-инструментов** (`cad_code_search` + `cad_code_execute`), исполняющий асинхронный **TypeScript / JavaScript** в изолированной песочнице (`node:vm` внутри одноразового Worker без ФС и сети). Поддерживает генерацию компактных `.d.ts`-сигнатур (`include_typescript: true`, ресурс `codemode://types.d.ts`), перехват бинарных вложений внутри скрипта (`cad.callWithAttachments`) и сессионный кэш промежуточных моделей (`cad.stash`). Экономит >90% контекста агента.
3. **Единый агентский CLI (`./bin/osv.mjs`) + OpenCLI (`opencli.json` и `@jackwener/opencli`)** — мгновенный терминальный запуск без `build:geometry` pre-hook, файловый ввод/вывод (`check`, `export`, `call --set k=@file`), автогенерация контракта OpenCLI Specification (`opencli.json`) и готовые zero-config адаптеры `clis/openscad-viewer/*.ts` для `@jackwener/opencli`.

## Сборка локального интеграционного пакета

Из корня установленного проекта:

```sh
npm ci
node scripts/package-rush-plugin.mjs
node scripts/smoke-rush-plugin.mjs
```

Результаты сохраняются в `.local-integrations/`:

### 1. Классический MCP
- `rush/` — плагин с `.codex-plugin/plugin.json`, `.claude-plugin/plugin.json`, `launch.mjs` и `skills/` (`rush`, `rush-codemode`, `openscad-opencli`).
- `claude-desktop.json`, `claude-code.json`, `cursor.json` — запись `mcpServers.rush`.
- `vscode.json` — запись `servers.rush` для `.vscode/mcp.json`.
- `codex.toml` — секция `[mcp_servers.rush]`.
- `opencode.json` — конфигурация `mcp.rush` (`type: "local"`) + путь к `skills`.

### 2. Code Mode (MCP-сервер + CLI)
- `rush/launch-codemode.mjs` и `rush/skills/rush-codemode/SKILL.md`.
- `claude-desktop-codemode.json`, `claude-code-codemode.json`, `cursor-codemode.json`, `vscode-codemode.json`, `codex-codemode.toml`, `opencode-codemode.json`.

### 3. Единый CLI `osv` и OpenCLI
- `.local-integrations/opencli/opencli.json` — сгенерированный манифест OpenCLI Specification (`1.0.0-alpha.16`) со всеми командами и инструментами.
- `.local-integrations/opencli/clis/openscad-viewer/` — готовые адаптеры для копирования в `~/.opencli/clis/openscad-viewer` (`@jackwener/opencli`).
- Быстрый прямой вызов из репозитория:
  ```sh
  ./bin/osv.mjs tools step --domain exchange --dts
  ./bin/osv.mjs check examples/rush/planetary-spinner.r
  ./bin/osv.mjs export examples/rush/planetary-spinner.r -o out/spinner.3mf
  ./bin/osv.mjs editor status
  ```

## Двусторонний мост с живой вкладкой браузера (`localEditorBridge`)

При запущенном `npm run dev` (по умолчанию `127.0.0.1:5173`) локальный MCP, Code Mode и CLI (`osv editor ...` / `opencli openscad-viewer ...`) поддерживают:
- `openscad_editor_status` / `osv editor status` — неразрушающая проверка готовности Vite и активной вкладки.
- `editor_inspect_state` / `osv editor state` — чтение активного режима (`code` / `solid` / `mesh`), метрик сцены, текущего выделения и Solid `DirectDocument`.
- `editor_open_document` / `osv editor open <file>` — открытие `OpenSCAD` (`.scad`), `Rush` (`.r`), `DirectDocument` (`.json`) и `STEP` (`.step` AP214/AP242) прямо в активной вкладке с подтверждением загрузки.
- `editor_capture_viewport` / `osv editor screenshot -o view.png` — снятие PNG-скриншота 3D-сцены (живой `<canvas>` с автоматическим ортографическим резервом, если GPU-буфер не сохранён).

## HTTP-сервер (`/mcp` и `/codemode`)

```sh
node --import tsx --import ./src/mcp/registerRawSourceImports.mjs src/mcp/rushGraphHttp.ts
```

Слушает только loopback (`http://127.0.0.1:7433`, порт через `RUSH_GRAPH_PORT`, фильтрация доменов через `OPENSCAD_VIEWER_MCP_PROFILES`):
- `POST /mcp` — stateless доменные инструменты (`rush`, `direct`, `exchange`, `drawing`, `cam`, `cae`).
- `POST /codemode` — stateless песочница Code Mode с прогретым in-memory мостом и автоочисткой `cad.stash` между запросами.

## Обмен STEP / IGES, Direct Modeler и меш-форматы

- **STEP AP214/AP242 и IGES:** `cad_import_step` (включая конвертацию в `DirectDocument` через `include_direct_document: true`), `cad_export_step` (экспорт точного B-rep `v9` и сборок `DirectDocument` с вложенными группами, shared instances и цветами), `cad_import_iges`, `cad_export_iges`.
- **Direct Modeler:** `direct_create_document`, `openscad_direct_transaction`, `direct_inspect_document`, `direct_report` (3 ортографических PNG-вида + габариты), `direct_export` (`step`, `stl`, `stl_binary`, `3mf` с сохранением имён тел, групп и цветов, `obj`, `ply`, `off`, `amf`).
- **Проверки:** `node scripts/smoke-rush-plugin.mjs`, `node node_modules/vitest/vitest.mjs run tests/rushGraphHttp.test.ts tests/mcpCodeMode.test.ts tests/mcpOpenCliAndBridge.test.ts`.
