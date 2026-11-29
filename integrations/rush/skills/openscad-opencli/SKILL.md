---
name: openscad-opencli
description: Token-lean terminal CAD / Rush / B-rep / STEP / CAM / CAE & Live Browser Editor control via `./bin/osv.mjs`, OpenCLI Spec (`opencli.json`), or `@jackwener/opencli` (`opencli openscad-viewer ...`).
---

When shell execution is available and you want zero MCP schema overhead or direct file-to-file CAD/STEP/mesh I/O, use the unified `osv` CLI (or `opencli openscad-viewer` when `@jackwener/opencli` is installed).

## Core Commands (`./bin/osv.mjs`)

1. **Discover exact CLI + tool contracts without guessing `--help`:**
   - `./bin/osv.mjs tools [query] --domain <openscad|rush|direct|exchange|drawing|cam|cae> --dts` — prints compact TypeScript `.d.ts` signatures.
   - `./bin/osv.mjs spec` — emits the full OpenCLI Specification (`opencliVersion: "1.0.0-alpha.16"`).
2. **Validate & convert files directly on disk (no base64 / JSON escaping in prompts):**
   - `./bin/osv.mjs check <file.scad|file.r|file.step|file.iges|file.json|file.stl|file.3mf>`
   - `./bin/osv.mjs export <input> -o <output.step|output.3mf|output.stl|output.iges|output.svg>`
3. **Call any of the 65+ tools with `@file` / `@base64:file` injection:**
   - `./bin/osv.mjs call cad_export_step --set direct_document=@scene.json -o out/scene.step`
   - `./bin/osv.mjs call cam_print_readiness --set target.file_name=part.stl --set target.data_base64=@base64:part.stl`
4. **Run multi-step TypeScript Code Mode pipelines:**
   - `./bin/osv.mjs codemode -f workflow.ts --input '{"wall":2.4}'`
5. **Inspect & drive a live open browser editor tab (`http://127.0.0.1:5173`):**
   - `./bin/osv.mjs editor status`
   - `./bin/osv.mjs editor state --include-source`
   - `./bin/osv.mjs editor open part.step`
   - `./bin/osv.mjs editor screenshot -o viewport.png`
