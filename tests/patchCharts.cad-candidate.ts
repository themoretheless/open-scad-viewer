import { readFileSync } from 'node:fs'
import { beforeAll, it, expect } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { tessellateNurbsPatches } from '../src/kernel/geometry/reconstruction'
import { opticalLens } from '../src/kernel/nurbsConstructors'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { importStepSplines } from '../src/kernel/cadStepSplines'

beforeAll(warmGeometryKernel)
const lens = () => readFileSync('examples/rush/optical-lens.r', 'utf8')

it('uses the same oriented grid in the editor and in mesh exports without rewriting the authored basis', () => {
  const patches = opticalLens([0, 0, 0], [4, 3], [1, 2], 4)
  const data = { patches, faceIds: [7, 7, 7] }
  const m = tessellateNurbsPatches(data, 'auto', true)
  expect(m.charts).toHaveLength(3)
  expect(m.report.closed).toBe(true)
  const actual = m.report.signedVolumeMm3
  const exact = Math.PI * (12 + (0.75 * (49 + 104)) / 6)
  expect(Math.abs(actual - exact)).toBeLessThan(0.001 * exact)
  expect(m.report.errorBoundCertified).toBe(false)
  expect(m.charts![1]!.flippedForClosure).toBe(true)
  expect(m.charts![0]!.segments![1]).toBeGreaterThanOrEqual(96)
  expect(m.indices.length).toBeLessThanOrEqual(60000)
  const raw = compileRushFrontend(lens()).document
  const built = buildOwnNurbs(raw, { action: 'build' })
  expect(built.mesh!.indices).toEqual(m.indices)
  expect(() => buildOwnNurbs(raw, { action: 'export', format: 'stl' })).toThrow(/4 MiB.*stl_binary/)
  const binary = buildOwnNurbs(raw, { action: 'export', format: 'stl_binary' })
  if (!('artifact' in binary) || !binary.artifact || !('base64' in binary.artifact)) throw Error('Expected binary STL')
  const bytes = Buffer.from(binary.artifact.base64, 'base64')
  expect(bytes.readUInt32LE(80)).toBe(m.indices.length / 3)
  expect(bytes.length).toBe(84 + 50 * (m.indices.length / 3))
  let delta = 0
  for (let i = 0; i < m.indices.length; i++) {
    const start = 84 + Math.floor(i / 3) * 50 + 12 + (i % 3) * 12
    for (let k = 0; k < 3; k++)
      delta = Math.max(delta, Math.abs(bytes.readFloatLE(start + 4 * k) - m.positions[3 * m.indices[i]! + k]!))
  }
  expect(delta).toBeLessThan(0.00000025)
  const small = compileRushFrontend(lens().trim() + '.nurbs_patches_tessellate(segments:[12,48])').document
  const stl = buildOwnNurbs(small, { action: 'export', format: 'stl' })
  if (!('artifact' in stl) || !stl.artifact || !('text' in stl.artifact)) throw Error('Expected STL text')
  expect(stl.artifact.text.match(/facet normal/g)?.length).toBe(
    buildOwnNurbs(small, { action: 'build' }).mesh!.indices.length / 3,
  )
  const step = buildOwnNurbs(raw, { action: 'export', format: 'step' })
  if (!('artifact' in step) || !step.artifact || !('text' in step.artifact)) throw Error('Expected STEP text')
  const back = importStepSplines(step.artifact.text)
  expect(back.geometry).toEqual({ kind: 'surfaces', surfaces: patches })
})

it('accepts auto and independent axis resolutions in Rush and rejects malformed requests', () => {
  const build = (s: string) =>
    buildOwnNurbs(compileRushFrontend(lens().trim() + '.nurbs_patches_tessellate(segments:' + s + ')').document, {
      action: 'build',
    })
  expect(build('"auto"').mesh!.report.closed).toBe(true)
  const fixed = build('[4,24]').mesh!
  // Each collapsed pole removes one triangle per angular sector.
  expect(fixed.indices.length / 3).toEqual(3 * 2 * 4 * 24 - 48)
  for (const bad of ['[1,0]', '[8mm,2]', '[128,128]', '[4,5,6]', '"none"']) expect(() => build(bad)).toThrow()
})

it('keeps knot lines in a bounded grid, including when the requested counts are at the budget limit', () => {
  const k = [0, 0, 1, 1]
  const s = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [0, 0, 0.233, 1, 1],
    knotsV: k,
    controlPoints: [0, 2, 3].map((x, i) => [0, 1].map(y => [x, y, i === 1 ? 1 : 0])),
    weights: [
      [1, 1],
      [1, 1],
      [1, 1],
    ],
  }
  const set = { patches: [s], faceIds: [6] }
  const m = tessellateNurbsPatches(set, [3, 11], true)
  expect(m.charts![0]!.segments).toEqual([3, 11])
  expect(Array.from(m.charts![0]!.uv)).toContain(0.233)
  expect(m.indices.length / 3).toBe(4 * 11 * 2)
  expect(() => tessellateNurbsPatches(set, [100, 100])).toThrow(/budget/)
})
