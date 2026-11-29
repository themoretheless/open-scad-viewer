---
name: rush-codemode
description: Token-efficient CAD / OpenSCAD / Rush / B-rep / STEP / CAM / CAE modeling using Code Mode (cad_code_search + cad_code_execute or standalone codemode / osv CLI) with TypeScript support, .d.ts discovery, attachments, and session stash.
---

Use Code Mode whenever `cad_code_search` and `cad_code_execute` are connected, or through `./bin/osv.mjs codemode` / `npm run --silent codemode -- ...`.

## Workflow

1. **Discover compact TypeScript `.d.ts` signatures lazily:**
   - Call `cad_code_search` with `query` or `domain` (`openscad`, `rush`, `direct`, `exchange`, `drawing`, `cam`, `cae`) and **`include_typescript: true`** (4–6x smaller than raw JSON Schemas), or read `codemode://types.d.ts`.
2. **Read language contracts inside the sandbox when needed:**
   - `await cad.readResource("openscad://language/rush-1")` (`// @rush/1` and `rush/ir-1`)
   - `await cad.readResource("openscad://language/rush-nurbs-1")` (`rush/nurbs-1`)
   - `await cad.readResource("direct://schema")` (`DirectDocument` + action script)
   - `await cad.readResource("cae://guide")` (structural & printed solid FEM)
3. **Author TypeScript or JavaScript pipelines in `cad_code_execute`:**
   - Type annotations (`interface`, `: number`, `as const`) are stripped natively via Node `stripTypeScriptTypes`.
   - Chain binary/text exports inside one script via `const exp = await cad.callWithAttachments("rush_export", { document, format: "stl_binary" })` (`exp.attachments[0].data_base64`).
   - Keep multi-megabyte `DirectDocument` or `STEP` intermediates across turns in `await cad.stash.put("draft", doc)` / `await cad.stash.get("draft")` instead of returning huge strings to the prompt.
   - Set `read_only: true` for pure verification runs; set `forward_attachments: true` when returning PNG previews (`rush_report`, `direct_report`, `editor_capture_viewport`) or export blobs to the host.

## Example (`cad_code_execute`)

```ts
interface CheckSummary { volume_mm3: number; watertight: boolean }
const compiled = await tools.rush_frontend_compile({
  source: `// @rush/1
param width = 24mm range 10mm..60mm
param wall = 2mm range 1.2mm..5mm
outer = box([width, 18mm, 12mm])
inner = box([width - 2 * wall, 18mm - 2 * wall, 12mm]).translate(x: wall, y: wall, z: wall)
body = difference(outer, inner)
show body
assert body.isWatertight()`,
});
const exported = await cad.callWithAttachments("rush_export", {
  document: compiled.document,
  format: "stl_binary",
});
const mesh = await tools.mesh_inspect({
  target: { file_name: "enclosure.stl", data_base64: exported.attachments[0]!.data_base64! },
});
await cad.stash.put("enclosure-ir", compiled.document);
const summary: CheckSummary = { volume_mm3: mesh.volume_mm3, watertight: mesh.watertight };
return summary;
```
