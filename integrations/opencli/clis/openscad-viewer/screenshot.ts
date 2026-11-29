import { defineOpenCliAdapter, runOsvJson } from './_adapter.ts'

export default defineOpenCliAdapter({
  site: 'openscad-viewer',
  name: 'screenshot',
  description: 'Capture a PNG screenshot of the live browser 3D viewport',
  domain: '127.0.0.1:5173',
  strategy: 'public',
  browser: false,
  args: [
    { name: 'output', type: 'string', required: true, help: 'Destination PNG file path' },
    { name: 'port', type: 'int', default: 5173, help: 'Local Vite browser editor port' },
  ],
  columns: ['output', 'capture_source', 'width', 'height', 'byte_length'],
  async run({ args }) {
    const res = await runOsvJson([
      'editor',
      'screenshot',
      '-o',
      String(args.output),
      '--port',
      String(args.port ?? 5173),
    ])
    return [res]
  },
})
