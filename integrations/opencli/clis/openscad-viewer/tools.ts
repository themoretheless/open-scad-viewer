import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'tools',
  description: 'Search CAD / Rush / B-rep / STEP / CAM / CAE tools and inspect compact TypeScript signatures',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'query', type: 'string', help: 'Search keyword (e.g. step, fillet, slice, truss)' },
    { name: 'domain', type: 'string', help: 'Domain filter: openscad | rush | direct | exchange | drawing | cam | cae' },
    { name: 'limit', type: 'int', default: 25, help: 'Maximum tools to list' },
  ],
  columns: ['name', 'domain', 'readOnly', 'requiredProperties', 'description'],
  async run({ args }) {
    const cliArgs = ['tools', '--limit', String(args.limit ?? 25)]
    if (args.query) cliArgs.push(String(args.query))
    if (args.domain) cliArgs.push('--domain', String(args.domain))
    const res = await runOsvJson<{ tools: Array<Record<string, unknown>> }>(cliArgs)
    return res.tools
  },
})
