import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'export',
  description: 'Export or convert a CAD/mesh file (.scad, .r, .json, .step, .iges, mesh) to STEP, IGES, 3MF, STL, OBJ, or SVG',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'input', type: 'string', required: true, help: 'Input CAD or mesh file path' },
    { name: 'output', type: 'string', required: true, help: 'Output file path' },
    { name: 'format', type: 'string', help: 'Optional target format override (step, iges, 3mf, stl, stl_binary, obj, svg)' },
  ],
  columns: ['kind', 'format', 'path', 'byte_length'],
  async run({ args }) {
    const cliArgs = ['export', String(args.input), '-o', String(args.output)]
    if (args.format) cliArgs.push('--format', String(args.format))
    const res = await runOsvJson(cliArgs)
    return [res]
  },
})
