import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { section, saddle } from './helpers/ruledFixtures'
import {
  makeRuledSolid,
  inspectRuledStack,
  ruledBoolean,
  booleanNurbsBrep,
  sliceRuledSolid,
  partitionRuledBoolean,
} from '../src/kernel/geometry/brep'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
it('partitions rational multi-span solids, then puts the material back', () => {
  const surfaces = [0, 4, 1, 3].map(section)
  const a = makeRuledSolid(section(0), section(4)).model
  const b = makeRuledSolid(section(1), section(3)).model
  const r = ruledBoolean([a, b], 'difference')
  expect(r.stack).toEqual(inspectRuledStack(surfaces, 1e-6))
  expect(r.intervals).toEqual([
    [0, 1],
    [2, 3],
  ])
  expect(r.model.bodies).toHaveLength(2)
  expect(ruledBoolean([r.model, b], 'union').model.faces).toEqual(a.faces)
  expect(booleanNurbsBrep(a, b, 'difference').bodies).toHaveLength(2)
  expect(() => makeRuledSolid(section(2), section(2))).toThrow()
})
it('compiles a layered Rush part and exports both skins from its retained body', () => {
  const text = readFileSync('examples/rush/ruled-laminate.r', 'utf8')
  const doc = compileRushFrontend(text).document
  const built = buildOwnNurbs(doc, { action: 'build' })
  if (!('mesh' in built) || !built.mesh) throw Error('Expected retained body display mesh')
  const mesh = built.mesh
  expect(mesh.indices.length).toBeGreaterThan(0)
  const r = buildOwnNurbs(doc, { action: 'export', format: 'step' })
  if (!('artifact' in r) || !r.artifact || !('text' in r.artifact)) throw Error('Expected STEP text')
  expect(r.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(2)
})

it('sews crossing roofs and cuts with the original freeform surface', () => {
  const base = saddle(0),
    a = makeRuledSolid(base, saddle(3)).model,
    cutter = saddle(3, true),
    b = makeRuledSolid(base, cutter).model
  const u = partitionRuledBoolean([a, b], 'xor')
  expect(u.model.bodies).toHaveLength(2)
  expect(u.partition.seamCount).toBe(1)
  expect(sliceRuledSolid(a, cutter).regions).toEqual(['interior', 'exterior'])
  expect(booleanNurbsBrep(a, b, 'xor').bodies).toHaveLength(2)
})
it('renders a parabolic Boolean and all four finite slice outcomes in Rush', () => {
  const c = readFileSync('examples/rush/ruled-slice.r', 'utf8')
  const cases = [
    readFileSync('examples/rush/ruled-saddle-cut.r', 'utf8'),
    ...['below', 'above', 'inside', 'outside'].map(part =>
      c.replace('stock.brep_ruled_below', 'stock.brep_ruled_' + part),
    ),
  ]
  for (const text of cases) {
    const doc = compileRushFrontend(text).document
    const built = buildOwnNurbs(doc, { action: 'build' })
    if (!('mesh' in built) || !built.mesh) throw Error('Expected retained body display mesh')
    const mesh = built.mesh
    expect(mesh.indices.length).toBeGreaterThan(0)
  }
})

it('creates a closed inner trim, then subtracts the two-face volume in Rush', () => {
  const src = readFileSync('examples/rush/ruled-lens-pocket.r', 'utf8')
  for (const name of ['lens', 'pocket']) {
    const text =
      name === 'pocket' ? src : src.replace(/^(base|stock|pocket) = .*$/gm, '').replace('show pocket.', 'show lens.')
    const doc = compileRushFrontend(text).document
    const built = buildOwnNurbs(doc, { action: 'build' })
    if (!('mesh' in built) || !built.mesh) throw Error('Expected an enclosed display mesh')
    expect(built.mesh.indices.length).toBeGreaterThan(0)
    const r = buildOwnNurbs(doc, { action: 'export', format: 'step' })
    if (!('artifact' in r) || !r.artifact || !('text' in r.artifact)) throw Error('Expected a STEP file')
    expect(r.artifact.text.match(/MANIFOLD_SOLID_BREP\(/g)).toHaveLength(1)
  }
})

it('compiles a finite reference trim and punch as scalar native UV data', () => {
  const src = readFileSync('examples/rush/ruled-frame.r', 'utf8')
  for (const [method, part] of [
    ['trim', 'keep'],
    ['punch', 'remove'],
  ] as const) {
    const doc = compileRushFrontend(src.replace('brep_ruled_trim', 'brep_ruled_' + method)).document
    expect(doc.nodes).toContainEqual(
      expect.objectContaining({ op: 'brep_ruled_trim', part, holes: [expect.any(Array)] }),
    )
  }
})
