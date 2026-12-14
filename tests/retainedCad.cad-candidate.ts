import { transformSelection } from '../src/app/directSolidTools'
import { inspectPolygonMesh } from '../src/kernel/geometry/polygon'
import { normalMargin } from '../src/kernel/geometry/normalMargin'
import { sampleBrepLoop } from '../src/kernel/geometry/brep'
import { quadraticContacts } from '../src/kernel/geometry/quadraticContacts'
import { beforeAll, expect, it } from 'vitest'
import { parseDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { createBrepBox, createBrepCylinder, analyzeNurbsBrep, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { recognizeAnalyticSurface } from '../src/kernel/geometry/analyticRecognition'
import { importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { graphSnapshot, fullRoundExchange } from '../src/kernel/retainedCadClient'
import type { GraphSnapshot, GraphRequest } from '../src/kernel/retainedCad'
import { applySolidFullRound } from '../src/kernel/solidFullRound'
import { exportSolidStepCurrent } from '../src/kernel/solidStepExchange'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { runCadWorker as worker } from './helpers/retainedCadWorker'

beforeAll(async () => {
  await warmGeometryKernel()
})
const box = (): DirectDocument => {
  const brep = createBrepBox([0, 0, 0], [4, 8, 6])
  const mesh = tessellateNurbsBrep(brep, 4)
  return parseDirectDocument(
    stringifyMeshJson({
      version: 1,
      units: 'cm',
      sketches: [],
      bodies: [{ id: 'b', name: 'Box', brep, mesh: { positions: mesh.positions, indices: mesh.indices } }],
    }),
  )
}
const operation = { id: 'b', action: 'create' as const, faces: [5, 4, 3] as [number, number, number], segments: 4 }
const column = (z: number, floorMm: number) => ({
  floorMm,
  roof: {
    degreeU: 1,
    degreeV: 1,
    knotsU: [0, 0, 1, 1],
    knotsV: [0, 0, 1, 1],
    controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, z + (x * y) / 4])),
    weights: [
      [1, 1],
      [1, 1],
    ],
  },
})
it('retains the source columns, disjoint XOR intervals and IDs through the worker', async () => {
  const request: GraphRequest = { action: 'capture', first: column(2, 0), second: column(3, 1), operation: 'xor' }
  const snapshot = await worker<'graphSnapshot'>({ kind: 'graphSnapshot', request })
  expect(snapshot.model.bodies).toHaveLength(2)
  const saved = JSON.stringify(snapshot)
  const restored = graphSnapshot({ action: 'restore', snapshot })
  snapshot.model.vertices[0]!.point[0] += 1
  expect(await restored).toEqual(JSON.parse(saved))
  await expect(graphSnapshot({ action: 'restore', snapshot })).rejects.toThrow()
  const forged: GraphSnapshot = JSON.parse(saved)
  forged.model.topologyIds!.faces.reverse()
  await expect(graphSnapshot({ action: 'restore', snapshot: forged })).rejects.toThrow()
  const empty = await worker<'graphSnapshot'>({
    kind: 'graphSnapshot',
    request: { ...request, first: snapshot.second },
  })
  expect(empty.model.bodies).toEqual([])
})

it('replays the exact result for STEP and preserves the editable body across all writes', async () => {
  const doc = applySolidFullRound(box(), operation)
  const body = doc.bodies[0]!,
    history = body.exactFullRound!.history
  const before = JSON.stringify(history)
  const copy = await worker<'fullRoundExchange'>({ kind: 'fullRoundExchange', history })
  expect(copy.permitsTopologyChange).toBe(false)
  expect(copy.model.faces).toHaveLength(7)
  expect(copy.model.edges).toHaveLength(15)
  expect(copy.supportErrorUpperMm).toBeLessThanOrEqual(copy.model.toleranceMm / 4)
  const exported = await worker<'stepExport'>({ kind: 'stepExport', request: { scope: 'body', body, units: 'in' } })
  for (const text of [exported.text, await exportSolidStepCurrent(body, 'm')]) {
    const imported = importDirectStepV9(text).model
    expect(imported.topologyIds?.faces).toEqual(copy.model.topologyIds?.faces)
    expect(imported.edges).toHaveLength(15)
    expect(analyzeNurbsBrep(imported).signedVolumeMm3).toBeCloseTo(144 + 12 * Math.PI, 6)
  }
  const assembly = await exportSolidStepAssembly(doc)
  expect(assembly.match(/=ADVANCED_FACE\(/g)).toHaveLength(7)
  expect(assembly).toContain('NEXT_ASSEMBLY_USAGE_OCCURRENCE')
  expect(JSON.stringify(body.exactFullRound!.history)).toBe(before)
  expect(body.brep).toBeUndefined()
  const edited = applySolidFullRound(doc, { ...operation, action: 'reselect', faces: [3, 2, 5] })
  expect(edited.bodies[0]!.exactFullRound!.history.cursor).toBe(1)
  const forged = { ...history, cursor: 1 }
  await expect(fullRoundExchange(forged)).rejects.toThrow()
  await expect(exportSolidStepCurrent({ ...body, exactFullRound: { history: forged, segments: 4 } })).rejects.toThrow()
})

it('recognizes cylindrical and planar supports without allowing topology changes', () => {
  const c = createBrepCylinder(2, 5)
  const reports = c.faces.map(f => recognizeAnalyticSurface(f.surface))
  expect(reports.every(r => r.withinTolerance && !r.permitsTopologyChange)).toBe(true)
  expect(reports.filter(r => r.carrier?.kind === 'plane')).toHaveLength(2)
  expect(reports.some(r => r.carrier?.kind === 'cylinder')).toBe(true)
})

it('checks the surface body wire, saved graph, display mesh and empty result before commit', async () => {
  const request: GraphRequest = {
    action: 'capture',
    first: column(3, 0),
    second: column(2, 0),
    operation: 'difference',
  }
  const job = { kind: 'surfaceBody' as const, request }
  const result = await worker<'surfaceBody'>(job)
  if (result.type !== 'graph') throw Error('Missing graph')
  const brep = result.snapshot.model
  expect(result.lines.length).toBe(brep.edges.length)
  expect(result.mesh!.indices.length).toBeGreaterThan(0)
  const body = { id: 'graph', name: 'Roof difference', brep, mesh: result.mesh! }
  const restored = parseDirectDocument(stringifyMeshJson({ version: 1, sketches: [], bodies: [body] }))
  expect(restored.bodies[0]?.brep).toEqual(brep)
  const copy = await worker<'surfaceBody'>({
    kind: 'surfaceBody',
    request: { action: 'restore', snapshot: result.snapshot },
  })
  expect(copy).toEqual(result)
  const expected = mainSolidExpectation(job)
  expect(mainSolidResult(expected, { ...copy, mesh: null })).toBe(false)
  expect(mainSolidResult(expected, { ...copy, lines: [] })).toBe(false)
  const wrong = structuredClone(result)
  wrong.mesh!.indices[0] = 0xffffffff
  expect(mainSolidResult(expected, wrong)).toBe(false)
  const empty = await worker<'surfaceBody'>({ kind: 'surfaceBody', request: { ...request, first: request.second } })
  expect(empty).toMatchObject({ type: 'graph', lines: [], mesh: null, snapshot: { model: { bodies: [] } } })
})

it('only exposes the signed skin preview after whole-volume evidence and a closed tessellation', async () => {
  const surface = column(2, 0).roof
  for (const row of surface.controlPoints) for (const p of row) p[2] = 2
  const request = { action: 'thicken' as const, surface, thicknessMm: -0.25, normalToleranceMm: 1e-6 }
  const job = { kind: 'surfaceBody' as const, request }
  const result = await worker<'surfaceBody'>(job)
  if (result.type !== 'patch') throw Error('Missing surface body')
  expect(result.skin.solidGeometryCertified).toBe(true)
  expect(result.lines.length).toBe(12)
  expect(result.skin.volumeEmbedding?.orientation).toBe(-1)
  expect(result.mesh!.indices.length).toBeGreaterThan(0)
  const expected = mainSolidExpectation(job)
  const forged = structuredClone(result)
  forged.skin.volumeEmbedding!.orientation = 1
  expect(mainSolidResult(expected, forged)).toBe(false)
  expect(mainSolidResult(expected, { ...result, skin: { ...result.skin, continuousThicknessErrorUpperMm: 1 } })).toBe(
    false,
  )
  const wrong = structuredClone(result)
  wrong.lines[0]![1]![1] = Infinity
  expect(mainSolidResult(expected, wrong)).toBe(false)
  expect(mainSolidResult(expected, { ...result, skin: { ...result.skin, agreementComplete: false } })).toBe(false)
  const failed = await worker<'surfaceBody'>({
    kind: 'surfaceBody',
    request: { ...request, surface: column(2, 0).roof, normalToleranceMm: 1e-9 },
  })
  expect(failed).toMatchObject({
    type: 'patch',
    mesh: null,
    lines: [],
    skin: { solidGeometryCertified: false, model: null },
  })
})

it('preserves a non-binary isolated contact on the actual geometry ABI', () => {
  const knots = [0, 0, 0, 1, 1, 1]
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: knots,
    knotsV: knots,
    controlPoints: [1, -2, 4].map((x, i) => [4, -6, 9].map((y, j) => [i / 2, j / 2, x + y])),
    weights: Array(3).fill([1, 1, 1]),
  }
  const plane = { normal: [0, 0, 1] as [number, number, number], offset: 0 }
  expect(quadraticContacts({ surface, plane })).toMatchObject({
    status: 'resolved',
    permitsTopologyChange: false,
    points: [{ first: [1 / 3, 2 / 5], second: null, multiplicity: 2 }],
    branches: [],
  })
  expect(quadraticContacts({ surface, plane, options: { maxBoxes: 1 } })).toEqual({
    status: 'unresolved',
    permitsTopologyChange: false,
  })
})

it('keeps a blind cut, through cut and cavity editable across a change in the footprint', async () => {
  const part = (from: number, to: number, floorMm: number, z: number, scale: number) => {
    const grid = [from, (from + to) / 2, to]
    const knots = [0, 0, 0, 1, 1, 1]
    return {
      floorMm,
      toleranceMm: 1e-7,
      roof: {
        degreeU: 2,
        degreeV: 2,
        knotsU: knots,
        knotsV: knots,
        weights: grid.map(() => [1, 1, 1]),
        controlPoints: grid.map(x => grid.map(y => [x, y, z + scale * x * y])),
      },
    }
  }
  for (const [floor, top, volume] of [
    [1, 2, 62],
    [-1, 6, 51],
    [2, 6, 59],
  ] as const) {
    const request: GraphRequest = {
      action: 'capture',
      first: part(0, 4, 0, 4, 1 / 16),
      second: part(1, 3, floor, top, 1 / 8),
      operation: 'difference',
    }
    const result = await worker<'surfaceBody'>({ kind: 'surfaceBody', request })
    if (result.type !== 'graph') throw Error('Missing graph')
    const { snapshot, mesh, lines } = result
    expect(snapshot.model.shells.length).toBe(floor === 1 ? 2 : 1)
    expect(mesh!.indices.length).toBeGreaterThan(0)
    expect(lines).toHaveLength(snapshot.model.edges.length)
    const restored = await graphSnapshot({ action: 'restore', snapshot })
    expect(restored.model.topologyIds).toEqual(snapshot.model.topologyIds)
    expect(analyzeNurbsBrep(restored.model).signedVolumeMm3).toBeCloseTo(volume, 6)
  }
})

it('retains both bounded nonrational branches on a multi-span UV clock', async () => {
  const { evaluateNurbsCurvePoints } = await import('../src/kernel/nurbsCurve')
  const knots = [0, 0, 0, 1, 1, 1]
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: knots,
    knotsV: knots,
    controlPoints: [0, -0.5, 0].map((u, i) => [0.25, -0.25, 0.25].map((v, j) => [i * 0.5, j * 0.5, u + v])),
    weights: Array(3).fill([1, 1, 1]),
  }
  const plane = { normal: [0, 0, 1] as [number, number, number], offset: 0 }
  const r = quadraticContacts({ surface, plane })
  if (r.status !== 'resolved') throw Error('Unresolved circle')
  expect(r.branches).toHaveLength(2)
  for (const arc of r.branches) {
    expect(arc.first.controlPoints.length).toBeGreaterThan(arc.first.degree + 1)
    expect(arc.imageErrorUpper).toBeLessThanOrEqual(1e-9)
    const points = evaluateNurbsCurvePoints(
      arc.first,
      Array.from({ length: 129 }, (_, i) => i / 128),
    )
    for (const p of points) expect(Math.hypot(p[0]! - 0.5, p[1]! - 0.5)).toBeCloseTo(0.5, 9)
  }
  expect(quadraticContacts({ surface, plane, options: { maxBoxes: r.boxesVisited - 1 } })).toEqual({
    status: 'unresolved',
    permitsTopologyChange: false,
  })
})

it('reports spanwise regularity separately from topology and retains reversed pcurve windows', () => {
  const model = createBrepBox([0, 0, 0], [4, 8, 6])
  const surface = structuredClone(model.faces[0]!.surface)
  const bound = normalMargin(surface, 64)
  expect(bound.status).toBe('regular')
  expect(bound.lowerBound).toBeGreaterThan(0)
  surface.controlPoints[0]![1] = surface.controlPoints[0]![0]!
  expect(normalMargin(surface, 64)).toMatchObject({
    status: 'regular-away-from-poles',
    collapsed: [true, false, false, false],
    lowerBound: 0,
  })
  surface.controlPoints[1]![1] = surface.controlPoints[1]![0]!
  expect(normalMargin(surface, 64)).toMatchObject({
    status: 'unresolved',
    lowerBound: null,
    reducedLowerBound: null,
    permitsTopologyChange: false,
  })
  const expected = sampleBrepLoop(model, 0)
  const wire = model.loops[expected.loopIndex]!
  for (const [i, c] of wire.coedges.entries()) {
    const [a, b] = c.pcurve.controlPoints
    const at = (t: number) => a!.map((x, k) => x + t * (b![k]! - x))
    c.pcurve.controlPoints = i % 2 ? [at(3), at(-1)] : [at(-1), at(3)]
    c.pcurve.knots = [2, 2, 6, 6]
    c.trim = {
      curveParameter: [0, 1],
      pcurveParameter: i % 2 ? [5, 4] : [3, 4],
      periodicLift: [
        [0, 0],
        [0, 0],
      ],
    }
  }
  expect(sampleBrepLoop(model, 0, expected.loopIndex, 8)).toEqual(expected)
  expect(() => sampleBrepLoop(model, 1, expected.loopIndex, 8)).toThrow()
})

it('places the rational Full Round before rebuilding its mesh and STEP representation', async () => {
  const doc = applySolidFullRound(box(), operation)
  const next = transformSelection(doc, ['b'], [8, 2, -3], [0, 0, 1], 0, 1)
  const body = next.bodies[0]!
  expect(body.brep).toBeUndefined()
  expect(inspectPolygonMesh(body.mesh)).toMatchObject({ closed: true, degenerateTriangles: 0, orientationConflicts: 0 })
  const history = body.exactFullRound!.history
  const source = history.revisions[0]!.artifact.source as ReturnType<typeof createBrepBox>
  expect(source.vertices[0]!.point).toEqual([8, 2, -3])
  const placed = fullRoundExchange(history)
  expect((await placed).model.vertices.every(v => v.point[0] >= 8 - 1e-8 && v.point[0] <= 12 + 1e-8)).toBe(true)
  const assembly = await exportSolidStepAssembly(next)
  expect(assembly.match(/=ADVANCED_FACE\(/g)).toHaveLength(7)
  expect(doc.bodies[0]!.exactFullRound!.history).not.toEqual(history)
})
