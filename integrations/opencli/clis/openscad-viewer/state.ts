import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'state',
  description: 'Read active workspace mode, scene metrics, live selection, and Solid draft from the browser tab',
  domain: '127.0.0.1:5173',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'port', type: 'int', default: 5173, help: 'Local Vite browser editor port' },
    { name: 'source', type: 'boolean', default: false, help: 'Include active editor source code' },
    { name: 'direct', type: 'boolean', default: false, help: 'Include serialized Solid DirectDocument JSON' },
  ],
  async run({ args }) {
    const cliArgs = ['editor', 'state', '--port', String(args.port ?? 5173)]
    if (args.source) cliArgs.push('--include-source')
    if (args.direct) cliArgs.push('--include-direct')
    return runOsvJson(cliArgs)
  },
})
