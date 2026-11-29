# RushGraph — интеграция с LLM (MCP и Code Mode)

Пакет предоставляет **два независимых режима подключения** к Claude Desktop, Claude Code, OpenCode, Cursor, VS Code и Codex:

1. **Классический MCP (`rush`)** — прямой доступ ко всем 60+ типизированным инструментам (`openscad_*`, `rush_*`, `direct_*`, `cad_*`, `cam_*`, `cae_*`), ресурсам и промптам; поддерживает фильтрацию доменов через `--profiles` (включая пресеты `modeling`, `manufacturing`, `cad`).
2. **Отдельный Code Mode (`rush-codemode`)** — компактный контур из **2 мета-инструментов** (`cad_code_search` + `cad_code_execute`), исполняющий асинхронный JS-код оркестрации в изолированной песочнице (`node:vm` внутри одноразового Worker без ФС и сети) поверх всего CAD-бэкенда, а также работающий как самостоятельный CLI (`npm run codemode -- search` / `exec`). Экономит ~90% стартового контекста агента.

## Локальный пакет

Из корня установленного проекта:

```sh
npm ci
node scripts/package-rush-plugin.mjs
node scripts/smoke-rush-plugin.mjs
```

Результаты находятся в `.local-integrations/`:

### Классический MCP
- `rush/` — плагин с `.codex-plugin/plugin.json`, `.claude-plugin/plugin.json`, `launch.mjs`, MCP-конфигурацией и `skills/rush`.
- `claude-desktop.json`, `claude-code.json`, `cursor.json` — запись `mcpServers.rush`.
- `vscode.json` — запись `servers.rush` для `.vscode/mcp.json`.
- `codex.toml` — секция `[mcp_servers.rush]`.
- `opencode.json` — конфигурация `mcp.rush` (`type: "local"`) + путь к `skills` для OpenCode (`opencode.ai`).

### Отдельный Code Mode (сервер + CLI)
- `rush/launch-codemode.mjs` и `rush/skills/rush-codemode/SKILL.md` — отдельный лаунчер и инструкция для Code Mode.
- `claude-desktop-codemode.json`, `claude-code-codemode.json`, `cursor-codemode.json`, `vscode-codemode.json`, `codex-codemode.toml`, `opencode-codemode.json` — готовые конфигурации для подключения **только** Code Mode без загрузки 60+ схем инструментов.
- Прямой запуск из терминала без MCP-сессии:
  ```sh
  npm run --silent codemode -- search "boolean" --domain direct --schemas
  npm run --silent codemode -- exec --read-only -e "const c = await tools.openscad_check({ source: 'cube([10,20,5]);', quality: 'full' }); return c.analysis.volume;"
  ```

Объединяйте записи с существующими настройками, не заменяйте весь файл. Не включайте одновременно плагин и отдельную конфигурацию того же сервера. Пакет не устанавливает себя и не изменяет настройки клиентов.

Конфигурации содержат абсолютные пути к Node.js, плагину и проекту. Проект с установленными зависимостями должен оставаться на месте. После переноса запускайте упаковку с новым каталогом назначения: `node scripts/package-rush-plugin.mjs /absolute/new/directory`. Это пакет для установленного checkout, не автономный MCPB с включёнными нативными зависимостями. Архивирование папки не делает её переносимой на другой компьютер.

Каждый локальный клиент получает отдельный временный каталог моделей. Документы и нужные экспортированные файлы следует сохранять в проект; каталог MCP исчезает при остановке процесса.

## HTTP для веб-чатов

```sh
node --import tsx src/mcp/rushGraphHttp.ts
```

Адрес на этой машине: `http://127.0.0.1:7433/mcp`. Порт меняется через `RUSH_GRAPH_PORT`. Процесс слушает только loopback. Для веб-клиентов разместите перед ним HTTPS reverse proxy либо согласованный туннель. Веб-клиенту указывается HTTPS URL с путём `/mcp`, а не локальная JSON-конфигурация.

HTTP-профиль предоставляет `rush_language`, `rush_compile`, `rush_check`, `rush_set_parameters`, `rush_report`, `rush_export`. Описание языка доступно как инструмент и ресурс, чтобы не зависеть от поддержки ресурсов клиентом. Экспорт возвращает встроенный MCP-ресурс STL/3MF/OBJ/PLY/OFF/AMF, до 4 MiB; отображение/скачивание вложения зависит от клиента. Постоянного хранилища и публичных ссылок на файлы нет.

HTTP-профиль stateless, без собственной авторизации. Он рассчитан на доверенное подключение через туннель или шлюз доступа. Для публичного многопользовательского размещения требуется настроить аутентификацию на шлюзе, совместимую с целевым клиентом (например OAuth). Не считайте наличие HTTPS авторизацией. Ограничения: 2 одновременных HTTP-запроса, тело до 256 KiB, таймаут 30 секунд; геометрия исполняется в изолированном worker. Запросы с браузерным Origin отклоняются — это серверное MCP-подключение, не прямой fetch из страницы.

Публичный адрес, туннель и OAuth этим пакетом автоматически не создаются. Подключение к аккаунтам ChatGPT/Claude и их ограничениям нужно проверять после выбора размещения.

## Проверки

`node scripts/smoke-rush-plugin.mjs` запускает именно сгенерированную конфигурацию из постороннего рабочего каталога, читает ресурс языка, строит реальную геометрию и проверяет структурированную ошибку ограничения.

`npx vitest run tests/rushGraphHttp.test.ts` проверяет HTTP handshake, обнаружение инструментов, построение, STL-экспорт и ограничения входящих запросов.

## Документация клиентов

- [Claude local MCP](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop)
- [Claude Code MCP](https://code.claude.com/docs/en/mcp)
- [Cursor MCP](https://prod.cursor.com/docs/mcp)
- [VS Code MCP](https://code.visualstudio.com/docs/agent-customization/mcp-servers)
- [ChatGPT: подключение и проверка](https://developers.openai.com/plugins/deploy/connect-chatgpt)

Наличие инструмента в клиенте не гарантирует, что любая выбранная LLM корректно использует схему. Печатность не гарантируется проверкой выражений; rush_report возвращает ограниченные PNG-превью, если клиент поддерживает изображения.

## Собственное NURBS-ядро

`rush_nurbs_language` передаёт схему и примеры отдельного контракта `rush/nurbs-1`. Расчёт рациональных кривых/поверхностей, редактирование, тесселяция и STL реализованы в проекте на TypeScript. Дополнительный геометрический пакет или Python не нужны. `rush_nurbs_build` возвращает определения, диагностику сетки и PNG; `rush_nurbs_export` — исходный JSON или поддерживаемый формат сетки. STEP и общие B-rep boolean-операции пока не реализованы. Проверка: `npx vitest run tests/nurbsCurve.test.ts tests/nurbsSurface.test.ts tests/nurbsTessellation.test.ts tests/rushGraphNurbs.test.ts tests/rushGraphNurbsMcp.test.ts`.

## Форматы экспорта

`rush_export` и `rush_nurbs_export`: `stl` (ASCII), `stl_binary`, `3mf`, `obj`, `ply`, `off`, `amf`. NURBS также сохраняет исходный `json`. STL/3MF/AMF требуют замкнутую ориентированную сетку. Файл содержит геометрию, без настроек слайсера, текстур и семантики сборки. Максимум 4 МиБ и 100000 треугольников. В панели браузера доступны STL/OBJ и выбор любого формата экспорта. Инструмент `mesh_convert` принимает файл STL/OBJ/PLY/OFF/AMF/3MF в base64 и возвращает его в любом из форматов экспорта.
