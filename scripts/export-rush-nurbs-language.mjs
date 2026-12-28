import { writeFileSync } from 'node:fs'
import { z } from 'zod/v4'
import {
  rushGraphNurbsSchema,
  RUSH_GRAPH_NURBS_GUIDE,
  RUSH_GRAPH_NURBS_EXAMPLE,
  RUSH_GRAPH_NURBS_SURFACE_EXAMPLE,
} from '../src/language/rushGraphNurbs.ts'
const write = (name, value) =>
  writeFileSync(
    new URL(`../docs/languages/${name}`, import.meta.url),
    typeof value === 'string' ? value : JSON.stringify(value, null, 2) + '\n',
  )
write('rush-nurbs-1.schema.json', z.toJSONSchema(rushGraphNurbsSchema))
write('rush-nurbs-1.example.json', RUSH_GRAPH_NURBS_EXAMPLE)
write('rush-nurbs-1.surface.example.json', RUSH_GRAPH_NURBS_SURFACE_EXAMPLE)
write(
  'rush-nurbs-1-prompt.md',
  `# RushGraph NURBS — инструкция для LLM\n\n${RUSH_GRAPH_NURBS_GUIDE}\n\n## MCP workflow\n\n1. Read rush_nurbs_language or openscad://language/rush-nurbs-1.\n2. Create a document and call rush_nurbs_compile for graph validation and parameter resolution.\n3. Call rush_nurbs_evaluate for numerical jets, rush_nurbs_build for evaluated definitions, mesh diagnostics and preview images.\n4. Keep JSON for editable rational data. Use \`brep_exchange_export\` on supported retained B-reps for STEP or IGES. Use STL, 3MF or AMF for closed meshes and OBJ, PLY or OFF for open meshes. Check topology, orientation and self-intersection status separately.\n\nUse \`brep_make_graph_solid\`, \`brep_miter_shell\` and \`brep_thicken_surface\` directly through MCP, Code Mode or OpenCLI. For the corresponding Rush operations in the browser, load the matching CAD and language candidates. Unsupported operations return errors.\n`,
)
