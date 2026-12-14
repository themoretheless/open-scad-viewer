import { defineConfig } from 'vitest/config'
import unit from './vitest.config.ts'
import { cadCandidatePlugin } from './scripts/cad-candidate.mjs'
import { svetPlugin } from './scripts/svet-vite-plugin.mjs'

export default defineConfig({
  plugins: [cadCandidatePlugin({ browserPreview: true }), svetPlugin()],
  resolve: unit.resolve,
  environments: unit.environments,
  ssr: unit.ssr,
  optimizeDeps: unit.optimizeDeps,
  cacheDir: 'node_modules/.vitest-cad-candidate',
  define: { __G1_SHARED_GEOMETRY_MODULE__: 'false' },
  test: {
    include: [
      'tests/*.cad-candidate.ts',
      'tests/solidMeasurements.test.ts',
      'tests/brepAnalytic.test.ts',
      'tests/brepRushGraph.test.ts',
      'tests/nurbsSurfaceDisplay.test.ts',
    ],
    environment: 'node',
    testTimeout: 300000,
    hookTimeout: 300000,
    maxWorkers: 1,
  },
})
