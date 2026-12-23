import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitest/config'
import { svetPlugin } from './scripts/svet-vite-plugin.mjs'
import {
  DIRECT_UI_SUITES,
  HEAVY_CAD_SUITES,
  HEAVY_UI_SUITES,
  QUALIFICATION_ARCHIVE_SUITES,
  SYSTEM_INTEGRATION_SUITES,
} from './tests/vitestSuites.ts'

const SVET_RUNTIME_PATH = fileURLToPath(new URL('./src/forma/svet-runtime.ts', import.meta.url))
const configuredWorkers = Number(process.env.VITEST_MAX_WORKERS)

export default defineConfig({
  plugins: [svetPlugin()],
  resolve: {
    alias: [
      { find: /^vue$/, replacement: SVET_RUNTIME_PATH },
      { find: /^@vue\/server-renderer$/, replacement: SVET_RUNTIME_PATH },
      { find: /^svet$/, replacement: SVET_RUNTIME_PATH },
    ],
  },
  environments: {
    client: {
      dev: {
        inline: true,
      },
    },
  },
  ssr: {
    noExternal: true,
  },
  optimizeDeps: {
    exclude: ['vue', '@vue/server-renderer'],
  },
  test: {
    // Geometry-heavy suites exceed the 5s default when the full run saturates all cores.
    testTimeout: 30000,
    hookTimeout: 30000,
    // Node takes its heap limit from the memory of the machine; the editor suite needs more than small runners get.
    execArgv: ['--max-old-space-size=4096'],
    // Limit worker count so WASM/worker-join timeouts do not trigger under full-load contention.
    maxWorkers: Number.isInteger(configuredWorkers) && configuredWorkers > 0 ? configuredWorkers : 4,
    projects: [
      {
        extends: true,
        test: {
          name: 'unit',
          environment: 'node',
          setupFiles: ['./tests/setupFastWasm.ts'],
          include: ['tests/**/*.test.ts'],
          exclude: [
            ...DIRECT_UI_SUITES,
            ...HEAVY_UI_SUITES,
            ...HEAVY_CAD_SUITES,
            ...SYSTEM_INTEGRATION_SUITES,
            ...QUALIFICATION_ARCHIVE_SUITES,
          ],
        },
      },
      {
        extends: true,
        test: {
          name: 'direct-ui',
          environment: './tests/directUiEnvironment.ts',
          include: DIRECT_UI_SUITES,
        },
      },
      {
        extends: true,
        test: {
          name: 'heavy-cad',
          environment: 'node',
          setupFiles: ['./tests/setupFastWasm.ts'],
          include: HEAVY_CAD_SUITES,
          testTimeout: 300000,
          hookTimeout: 300000,
        },
      },
      {
        extends: true,
        test: {
          name: 'heavy-ui',
          environment: './tests/directUiEnvironment.ts',
          include: HEAVY_UI_SUITES,
        },
      },
      {
        extends: true,
        test: {
          name: 'system-integration',
          environment: 'node',
          setupFiles: ['./tests/setupFastWasm.ts'],
          include: SYSTEM_INTEGRATION_SUITES,
        },
      },
      {
        extends: true,
        test: {
          name: 'qualification-archive',
          environment: 'node',
          setupFiles: ['./tests/setupFastWasm.ts'],
          include: QUALIFICATION_ARCHIVE_SUITES,
        },
      },
    ],
  },
})
