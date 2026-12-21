// @vitest-environment node
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { expect, it } from 'vitest'
import config from '../vite.config'

interface ChunkGroup {
  name: string
  test: RegExp
}

it('keeps every runtime evidence record in the chunk of the archive that reads it', () => {
  const output = (config as { build: { rolldownOptions?: { output: unknown }; rollupOptions?: { output: unknown } } })
    .build
  const { codeSplitting } = (output.rolldownOptions ?? output.rollupOptions)!.output as {
    codeSplitting: { groups: ChunkGroup[] }
  }
  const group = codeSplitting.groups.find(candidate => candidate.name === 'geometryExecution')!
  const archive = resolve('src/core/geometryExecution/runtimeEvidenceByVersion.ts')
  const imports = [...readFileSync(archive, 'utf8').matchAll(/from '(\.[^']+)'/g)].map(
    match => `${resolve(dirname(archive), match[1]!)}.ts`,
  )
  expect(imports.length).toBeGreaterThan(100)
  expect([archive, ...imports].filter(path => !group.test.test(path))).toEqual([])
})
