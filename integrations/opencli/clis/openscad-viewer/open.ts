import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'open',
  description: 'Open an OpenSCAD (.scad), Rush (.r), DirectDocument (.json), or STEP (.step) file in the live browser tab',
  domain: '127.0.0.1:5173',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'file', type: 'string', required: true, help: 'Path to .scad, .r, .json, or .step file' },
    { name: 'format', type: 'string', help: 'Optional format override: openscad | rush | direct | step' },
    { name: 'port', type: 'int', default: 5173, help: 'Local Vite browser editor port' },
  ],
  columns: ['status', 'opened_format', 'file_name', 'port'],
  async run({ args }) {
    const cliArgs = ['editor', 'open', String(args.file), '--port', String(args.port ?? 5173)]
    if (args.format) cliArgs.push('--format', String(args.format))
    const res = await runOsvJson<{ status: string; opened_format?: string; file_name?: string; port: number }>(cliArgs)
    return [res]
  },
})
