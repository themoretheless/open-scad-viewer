import { defineConfig } from 'vitest/config'
import candidate from './vitest.cad-candidate.config.mjs'

export default defineConfig({
  ...candidate,
  test: {
    ...candidate.test,
    include: ['tests/directModelerUi.test.ts'],
    testNamePattern: /N4 candidate /,
  },
})
