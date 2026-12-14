import { mergeConfig } from 'vite'
import base from './vite.config.ts'
import { cadCandidatePlugin } from './scripts/cad-candidate.mjs'

// Isolate Vite's module cache and serve the preview on a separate origin.
export default mergeConfig(base, {
  cacheDir: 'node_modules/.vite-cad-candidate',
  server: { host: '127.0.0.1', port: 5191 },
  plugins: [cadCandidatePlugin({ browserPreview: true })],
})
