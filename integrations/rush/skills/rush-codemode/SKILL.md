---
name: rush-codemode
description: Token-efficient CAD / OpenSCAD / Rush / B-rep / CAM / CAE modeling using Code Mode (cad_code_search + cad_code_execute or standalone codemode CLI) without loading 60+ tool schemas into context.
---

Use Code Mode whenever the `cad_code_search` and `cad_code_execute` tools are connected, or through the standalone CLI (`npm run --silent codemode -- search ...` / `npm run --silent codemode -- exec -e "..."`).

## Workflow

1. **Discover schemas lazily:** Call `cad_code_search` with `query` or `domain` (`openscad`, `rush`, `direct`, `exchange`, `drawing`, `cam`, `cae`) and `include_schemas: true` only for the tools you intend to invoke.
2. **Read language contracts inside the sandbox or via search:** For Rush (`// @rush/1` or `rush/ir-1`), inspect `await cad.readResource("openscad://language/rush-1")` or `await tools.rush_language({})`. For NURBS/B-rep, read `openscad://language/rush-nurbs-1`. For Direct B-rep transactions, read `direct://schema`. For CAE, read `cae://guide`.
3. **Batch multi-step CAD pipelines in one `cad_code_execute` call:**
   - Inside `cad_code_execute`, write async JavaScript using `await tools.<name>(args)` or `await cad.call(name, args)`.
   - Compile, validate geometry (`rush_check` / `openscad_check` / `brep_inspect_contacts` / `cam_print_readiness`), iterate parameter sweeps, and return **only** a concise JSON summary (`volume`, `bounds`, `checks`, `clearances`) rather than dumping large intermediate JSON/STEP/STL payloads into the conversation.
   - Set `read_only: true` when performing pure inspection or verification so mutating tools are blocked by the host.
   - Set `forward_attachments: true` only when you need the host to forward PNG views (`rush_report`, `rush_nurbs_build`) or binary export blobs (`rush_export`) back to the client.

## Example (`cad_code_execute`)

```js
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
const checked = await tools.rush_check({ document: compiled.document });
return {
  volume_mm3: checked.analysis.volume,
  bounds: checked.analysis.bounds,
  checks: checked.checks,
};
```
