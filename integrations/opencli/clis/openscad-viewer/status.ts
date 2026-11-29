import { defineOpenCliAdapter, resolveProjectRoot, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'status',
  description: 'Check OpenSCAD Viewer headless CAD engine and live browser editor tab status',
  domain: '127.0.0.1:5173',
  strategy: 'public',
  browser: false,
  args: [{ name: 'port', type: 'int', default: 5173, help: 'Local Vite browser editor port' }],
  columns: ['project_root', 'editor_port', 'editor_status'],
  async run({ args }) {
    const port = Number(args.port ?? 5173)
    const res = await runOsvJson<{ port: number; status: string }>(['editor', 'status', '--port', String(port)])
    return [
      {
        project_root: resolveProjectRoot(),
        editor_port: res.port,
        editor_status: res.status,
      },
    ]
  },
})
