import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
const source = readFileSync('examples/rush/linked-rings.r', 'utf8')
it('keeps the certified clearance in the Rush graph', () => {
  const doc = compileRushFrontend(source).document
  expect(doc.nodes).toContainEqual(expect.objectContaining({ op: 'brep_require_clearance' }))
})
it('shows two interlocking bodies and saves both as STEP solids', () => {
  const doc = compileRushFrontend(source).document
  const r = buildOwnNurbs(doc, { action: 'build' })
  if (!('mesh' in r) || !r.mesh) throw Error('Expected linked rings')
  expect(r.mesh.indices.length).toBeGreaterThan(0)
  const { construction } = r.report as { construction: Record<string, unknown> }
  expect(Object.values(construction)).toContainEqual(
    expect.objectContaining({
      measurement: expect.objectContaining({
        operation: 'brep_require_clearance',
        report: expect.objectContaining({ method: 'ringEnvelope', status: 'clear', lowerMm: 0.49 }),
      }),
    }),
  )
  const x = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in x) || !x.artifact || !('text' in x.artifact)) throw Error('Expected STEP')
  expect(x.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(2)
})
it('stops the construction when the specified gap cannot be met', () => {
  const doc = compileRushFrontend(source.replace('0.49mm', '0.51mm')).document
  expect(() => buildOwnNurbs(doc, { action: 'build' })).toThrow(/vertexBelowMinimum/)
})
