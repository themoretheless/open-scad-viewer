import { beforeAll, expect, it } from 'vitest'
import { DirectHistory, type DirectDocument } from '../src/app/directModeling'
import { applySolidBodyEdit, type SolidBodyEditOptions } from '../src/kernel/solidBodyEdit'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import {
  analyzeNurbsBrep,
  createBrepBox,
  createBrepCylinder,
  miterShell,
  tessellateNurbsBrep,
  thickenSurface,
} from '../src/kernel/geometry/brep'
import { retainedFaceBinding, retainedFaceIndices } from '../src/features/directModeler/useRetainedFaceSelection'
import { cadCandidateActive } from '../src/kernel/cadCandidate'
import { xySurface } from './helpers/cadKernelFixtures'
import { exportSolidStepCurrent } from '../src/kernel/solidStepExchange'
import { importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import { mainSolidExpectation, mainSolidResult, type MainSolidResponse } from '../src/kernel/mainSolidProtocol'

beforeAll(async () => {
  await warmGeometryKernel()
})

function example() {
  const brep = createBrepBox([0, 0, 0], [10, 8, 6])
  const mesh = tessellateNurbsBrep(brep, 4)
  const body = { id: 'b', name: 'Block', brep, mesh }
  const document: DirectDocument = { version: 1, sketches: [], bodies: [body] }
  const openings = [0, 2].map(k =>
    brep.faces.findIndex(f => f.surface.controlPoints.every(row => row.every(p => p[k] === [10, 8, 6][k]))),
  )
  const openingIds = openings.map(i => brep.topologyIds!.faces[i]!)
  const options: SolidBodyEditOptions = {
    id: 'b',
    operation: 'shell',
    face: -1,
    edges: [],
    openings,
    openingIds,
    segments: 4,
    distance: 1,
    radius: 1,
    endRadius: 1,
    filletMode: 'constant',
    axis: 'x',
    shellDirection: 'inward',
  }
  return { body, document, options, mesh }
}

it('preserves original openings across triangle order and rejects missing or ambiguous mesh identities', () => {
  expect(cadCandidateActive).toBe(true)
  const { body, mesh } = example()
  const ids = mesh.topologyFaceIds!
  const binding = retainedFaceBinding(body)
  expect(binding).toBeTruthy()
  const first = ids[0]!,
    other = ids.findIndex(id => id !== first)
  const expected = body.brep.topologyIds!.faces.indexOf(first)
  expect(retainedFaceIndices(binding, [[0], [0]])).toEqual([expected])
  expect(retainedFaceIndices(binding, [[0, other]])).toEqual([])
  expect(retainedFaceIndices(binding, [[-1]])).toEqual([])
  expect(retainedFaceBinding({ ...body, mesh: Object.assign({}, mesh, { topologyFaceIds: ids.slice(1) }) })).toBeNull()
  expect(
    retainedFaceBinding({
      ...body,
      mesh: Object.assign({}, mesh, { topologyFaceIds: ids.map((id, i) => (i === 0 ? 'missing' : id)) }),
    }),
  ).toBeNull()
})

it('commits a worker preview with two adjacent openings as one reversible document change, then exchanges cm', async () => {
  const { document, options, body } = example()
  const history = new DirectHistory(document)
  const before = history.document
  const job = { kind: 'bodyEdit' as const, document: before, options }
  const messages: MainSolidResponse[] = []
  const run = createMainSolidWorkerHandler(m => messages.push(m))
  await run({ id: 1, version: 1, job })
  const r = messages[0]!
  if (!r.ok) throw Error(JSON.stringify(r.error))
  expect(mainSolidResult(mainSolidExpectation(job), r.result)).toBe(true)
  history.commit(r.result as DirectDocument)
  const changed = history.document.bodies[0]!
  expect(changed.id).toBe(body.id)
  expect(changed.name).toBe(body.name)
  expect(analyzeNurbsBrep(changed.brep!).signedVolumeMm3).toBeCloseTo(210, 7)
  expect(before.bodies[0]?.brep?.faces).toHaveLength(6)
  history.undo()
  expect(history.document.bodies[0]?.brep).toEqual(before.bodies[0]?.brep)
  history.redo()
  expect(history.document.bodies[0]?.brep).toEqual(changed.brep)
  const imported = importDirectStepV9(await exportSolidStepCurrent(changed, 'cm')).model
  // STEP iterates shell uses. Face indices need not be the allocation order
  // of a generated model. Prove the stable names bind the same geometry.
  const original = changed.brep!
  for (const key of ['bodies', 'shells', 'faces', 'loops', 'edges', 'vertices'] as const)
    expect([...imported.topologyIds![key]].sort()).toEqual([...original.topologyIds![key]].sort())
  for (const [i, id] of original.topologyIds!.faces.entries()) {
    const j = imported.topologyIds!.faces.indexOf(id)
    const source = original.faces[i]!,
      roundtrip = imported.faces[j]!
    expect(imported.topologyIds!.loops[roundtrip.outer]).toBe(original.topologyIds!.loops[source.outer])
    expect(roundtrip.holes.map(k => imported.topologyIds!.loops[k]).sort()).toEqual(
      source.holes.map(k => original.topologyIds!.loops[k]).sort(),
    )
    const points = source.surface.controlPoints.flat(2)
    const saved = roundtrip.surface.controlPoints.flat(2)
    expect(saved).toHaveLength(points.length)
    for (const [k, point] of points.entries()) expect(saved[k]).toBeCloseTo(point, 12)
    expect(roundtrip.surface.weights).toEqual(source.surface.weights)
  }
  expect(analyzeNurbsBrep(imported).signedVolumeMm3).toBeCloseTo(210, 7)
  const outward = applySolidBodyEdit(before, { ...options, shellDirection: 'outward' })
  expect(analyzeNurbsBrep(outward.bodies[0]!.brep!).signedVolumeMm3).toBeCloseTo(290, 7)
  expect(() => applySolidBodyEdit(before, { ...options, openingIds: [...options.openingIds!].reverse() })).toThrow(
    /changed/,
  )
  expect(() => applySolidBodyEdit(before, { ...options, distance: 5 })).toThrow()
  expect(() => applySolidBodyEdit(before, { ...options, shellDirection: undefined })).toThrow()
})

it('handles one cylinder end, signed normals, exact cap rejection and bounded work', () => {
  const m = createBrepCylinder(5, 12)
  const i = m.faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === 12))
  const r = miterShell(m, [i], 1, 'inward')
  expect(analyzeNurbsBrep(r.model).signedVolumeMm3).toBeCloseTo(124 * Math.PI, 6)
  expect(() => miterShell(m, [i], 1, 'inward', 1)).toThrow()
  for (const d of [-0.25, 0.25]) {
    const skin = thickenSurface(xySurface, d)
    expect(skin).toMatchObject({
      stop: 'ConstructedCertifiedNormalDisplacement',
      roundingInclusiveThicknessCertified: true,
      agreementComplete: true,
      solidGeometryCertified: false,
    })
    const authored = thickenSurface(xySurface, d, { cap: skin.model!.faces[1]!.surface })
    expect(authored.model).toEqual(skin.model)
    expect(authored.continuousThicknessErrorUpperMm).toBeLessThanOrEqual(1e-6)
    expect(analyzeNurbsBrep(authored.model!).signedVolumeMm3).toBeCloseTo(0.25, 8)
    const rejected = thickenSurface(xySurface, d, { cap: xySurface })
    expect(rejected).toMatchObject({ stop: 'NormalOffsetExceedsTolerance', model: null })
    const sampled = thickenSurface(xySurface, d, { normalToleranceMm: null })
    expect(sampled).toMatchObject({ stop: 'ConstructedSampledThickness', roundingInclusiveThicknessCertified: false })
  }
})
