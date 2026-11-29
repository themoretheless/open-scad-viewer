import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'exec',
  description: 'Run a sandboxed TypeScript / JavaScript Code Mode CAD orchestration script',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'code', type: 'string', help: 'Inline TypeScript/JavaScript orchestration code' },
    { name: 'file', type: 'string', help: 'Path to .ts / .js Code Mode script file' },
    { name: 'input', type: 'string', help: 'JSON object string passed as global `input`' },
    { name: 'read_only', type: 'boolean', default: false, help: 'Block mutating tools and stash writes' },
  ],
  async run({ args }) {
    const cliArgs = ['codemode']
    if (args.code) cliArgs.push('-e', String(args.code))
    else if (args.file) cliArgs.push('-f', String(args.file))
    else throw new Error('Provide either --code or --file')
    if (args.input) cliArgs.push('--input', String(args.input))
    if (args.read_only) cliArgs.push('--read-only')
    return runOsvJson(cliArgs)
  },
})
