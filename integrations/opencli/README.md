# OpenCLI & Unified Agent CLI (`osv`)

Интеграция включает **два взаимодополняющих CLI-слоя** без протокольных накладных расходов MCP:

1. **Единый быстрый CLI проекта (`./bin/osv.mjs` / `npm run cli -- ...`)** с автогенерацией стандартизированного контракта **`opencli.json`** ([OpenCLI Specification](https://openclispec.org), `opencliVersion: "1.0.0-alpha.16"`). Запускается напрямую без `build:geometry` pre-hook.
2. **Пакет адаптеров `clis/openscad-viewer/*.ts` под [`@jackwener/opencli`](https://github.com/jackwener/opencli)** — zero-config команды `opencli openscad-viewer <cmd>` для управления как headless-ядром CAD/CAM/CAE, так и живой открытой вкладкой браузерного редактора (`http://127.0.0.1:5173`).

## 1. Прямой CLI (`./bin/osv.mjs`)

```sh
# Сгенерировать актуальный контракт OpenCLI Specification (со всеми 65+ инструментами)
./bin/osv.mjs spec -o opencli.json

# Найти инструменты или вывести компактные .d.ts сигнатуры для агента
./bin/osv.mjs tools step --domain exchange --dts

# Вызвать любой инструмент с подстановкой файлов (@текст и @base64:бинарь) и сохранением вложения (-o)
./bin/osv.mjs call cad_import_step --set step_text=@part.step --set include_mesh_preview=true
./bin/osv.mjs call direct_export --set document=@model.json --set format=3mf -o out/model.3mf

# Умная проверка и файловый экспорт с автоопределением формата (.scad, .r, .step, .iges, .json, .stl, .3mf)
./bin/osv.mjs check examples/rush/planetary-spinner.r
./bin/osv.mjs export examples/rush/planetary-spinner.r -o out/spinner.3mf

# Запустить TypeScript / JavaScript оркестрацию Code Mode из терминала
./bin/osv.mjs codemode --read-only -e "const fit: { fit_type: string } = await tools.cad_iso286_fit({ nominal_diameter_mm: 20, hole_zone: 'H7', shaft_zone: 'g6' }); return fit;"

# Двустороннее управление живой вкладкой браузерного редактора (npm run dev)
./bin/osv.mjs editor status
./bin/osv.mjs editor state --include-source
./bin/osv.mjs editor open model.step
./bin/osv.mjs editor screenshot -o out/viewport.png
```

## 2. Подключение к `@jackwener/opencli`

Сгенерируйте локальный интеграционный пакет (он автоматически пропишет `project-root.json` и `opencli.json`):

```sh
node scripts/package-rush-plugin.mjs
mkdir -p ~/.opencli/clis
cp -R .local-integrations/opencli/clis/openscad-viewer ~/.opencli/clis/
```

Доступные команды в `opencli`:
- `opencli openscad-viewer status` — статус headless-движка и открытой вкладки редактора.
- `opencli openscad-viewer state [--source] [--direct]` — активный режим (`code`/`solid`/`mesh`), метрики сцены, выделение и Solid-черновик.
- `opencli openscad-viewer open --file <path>` — открыть `.scad`, `.r`, `DirectDocument` `.json` или `.step` в активной вкладке.
- `opencli openscad-viewer screenshot --output view.png` — снять PNG-скриншот 3D-вьюпорта.
- `opencli openscad-viewer tools [--query ...] [--domain ...]` — поиск по всем CAD/CAM/CAE инструментам.
- `opencli openscad-viewer exec --code "<ts/js>"` — выполнение TypeScript/JS скрипта в песочнице Code Mode.
- `opencli openscad-viewer check --file <path>` — валидация любого поддерживаемого CAD/меш файла.
- `opencli openscad-viewer export --input <in> --output <out>` — конвертация и экспорт в `STEP`, `IGES`, `3MF`, `STL`, `OBJ`, `SVG`.
