import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
const source = readFileSync('examples/rush/linked-chain.r', 'utf8')
it('compiles the three solid occurrences in one assembly', () => {
  const doc = compileRushFrontend(source).document
  expect(doc.nodes).toContainEqual(
    expect.objectContaining({
      op: 'brep_assemble_solids',
      inputs: [expect.any(String), expect.any(String), expect.any(String)],
    }),
  )
})
it('exports the three interlocking members and diagnoses the first insufficient clearance', () => {
  const doc = compileRushFrontend(source).document
  const x = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in x) || !x.artifact || !('text' in x.artifact)) throw Error('Expected STEP')
  expect(x.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(3)
  const bad = compileRushFrontend(source.replace(',9mm]', ',9.25mm]')).document
  expect(() => buildOwnNurbs(bad, { action: 'build' })).toThrow(/parts 2 and 3 .*vertexBelowMinimum/)
})

it.each([
  ['linked-chain-edit', 3],
  ['sleeve-clearance', 2],
] as const)('exports assembled bodies from %s', (name, count) => {
  const doc = compileRushFrontend(readFileSync('examples/rush/' + name + '.r', 'utf8')).document
  const x = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in x) || !x.artifact || !('text' in x.artifact)) throw Error('Expected STEP')
  expect(x.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(count)
})

it.each(['clearance-arch', 'insert-shaft'])('compiles motion along the %s curve', name => {
  const doc = compileRushFrontend(readFileSync('examples/rush/' + name + '.r', 'utf8')).document
  expect(doc.nodes).toContainEqual(
    expect.objectContaining({
      op: 'brep_move_with_clearance',
      inputs: [expect.any(String), expect.any(String), expect.any(String)],
    }),
  )
})
it.each(['clearance-arch', 'insert-shaft'])('applies the complete trajectory in %s', name => {
  const src = readFileSync('examples/rush/' + name + '.r', 'utf8')
  const doc = compileRushFrontend(src).document
  const x = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in x) || !x.artifact || !('text' in x.artifact)) throw Error('Expected STEP')
  expect(x.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(2)
  if (name === 'clearance-arch') {
    const bad = compileRushFrontend(src.replace('[1,0.75,1]', '[1,0.001,1]')).document
    expect(() => buildOwnNurbs(bad, { action: 'build' })).toThrow(/vertexBelowMinimum/)
  }
})
