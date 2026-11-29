import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'check',
  description: 'Validate any OpenSCAD (.scad), Rush (.r), STEP (.step), IGES (.iges), Direct (.json), or mesh file',
  strategy: 'public',
  browser: false,
  args: [{ name: 'file', type: 'string', required: true, help: 'Input CAD or mesh file path' }],
  async run({ args }) {
    return runOsvJson(['check', String(args.file)])
  },
})
