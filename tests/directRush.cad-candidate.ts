import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { parseOpenSCAD } from '../src/language/openscadParser'
import { sceneMeshesToSolidDocument } from '../src/kernel/solidBridge'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import { isDirectJournal } from '../src/app/directJournal'
import { directHistory, type DirectDocument, type NurbsBrep } from '../src/kernel/geometry/brep'
import { createNativeGeometryArtifact } from '../src/core/nativeGeometry'
import { readNativeGeometryData } from '../src/kernel/nativeGeometrySnapshot'

beforeAll(async () => {
  await Promise.all([warmGeometryKernel(), warmLanguageKernel()])
})
const box = 'brep_box([0mm,0mm,0mm],[10mm,8mm,6mm])'
const record = box + '.brep_history_start()'
async function mesh(expression: string) {
  const scene = await parseOpenSCAD('// @rush/1\nshow ' + expression + '.brep_tessellate(4)')
  expect(scene.meshes).toHaveLength(1)
  const body = scene.meshes[0]!
  expect(body.faceIdsAuthoritative).toBe(true)
  expect(body.nativeGeometry?.kind).toBe('brep')
  return body
}
async function open(expression: string) {
  const body = sceneMeshesToSolidDocument([await mesh(expression)]).bodies[0]!
  expect(body.brep).toBeDefined()
  return body
}
it('uses canonical edge and vertex references in the journal passed to Solid', async () => {
  const body = await open(record + '.brep_split_edge(0,0.4).brep_split_edge(2,0.6).brep_split_face(0,[8,9])')
  expect(body.brep?.faces).toHaveLength(7)
  expect(isDirectJournal(body.directJournal)).toBe(true)
  const state = directHistory({ action: 'undo', document: body.directJournal!, current: body.brep! })
  expect(state.model.faces).toHaveLength(6)
  expect(state.model.vertices).toHaveLength(10)
  const last = directHistory({ action: 'redo', document: state.document, current: state.model })
  expect(last.steps[2]?.edit).toMatchObject({
    kind: 'split-face',
    vertices: state.model.topologyIds!.vertices.slice(8),
  })
  expect(last.model).toEqual(body.brep)
})

it('keeps redo, suppression and branch edits distinct in source history', async () => {
  const offset = record + '.brep_offset_face(1,1mm)'
  const shifted = offset + '.brep_offset_face(3,1mm)'
  const old = await open(shifted + '.brep_history_checkout(1)')
  expect(old.directJournal?.cursor).toBe(1)
  const redo = directHistory({ action: 'redo', document: old.directJournal!, current: old.brep! })
  expect(redo.steps.at(-1)?.report?.volumeAfterMm3).toBeCloseTo(616, 6)
  const branch = await open(shifted + '.brep_history_checkout(1).brep_offset_face(3,2mm)')
  const newState = directHistory({ action: 'replay', document: branch.directJournal!, current: branch.brep! })
  expect(newState.steps.at(-1)?.report?.volumeAfterMm3).toBeCloseTo(672, 6)
  const hidden = await open(shifted + '.brep_history_suppress(1,true)')
  expect(hidden.brep?.vertices).toEqual(old.brep?.vertices)
  const removed = await open(shifted + '.brep_history_remove(1)')
  expect(removed.brep?.vertices).toEqual(old.brep?.vertices)
})

it.each([
  ['whole tensor grid', 'brep_cylinder(2mm,8mm).brep_history_start().brep_merge_grid([0,1,2,3])'],
  ['face seam', record + '.brep_split_face(0,[0,2]).brep_join_faces(12)'],
  ['edge vertex', record + '.brep_split_edge(0,0.5).brep_join_edges(12,8)'],
  ['one face for several', record + '.brep_split_face(0,[0,2]).brep_reface([0,6],"best")'],
  ['another radius of a round', record + '.brep_round_edge(0,1mm).brep_resize_round([3],2mm,false)'],
  ['support replacement', 'brep_tube(10mm,4mm,5mm).brep_history_start().brep_replace_support(5,"tube",[12mm,3mm])'],
  [
    'feature recognition',
    record + '.brep_round_edge(0,1mm).brep_recognize_features().brep_defeature(false,false,true,true)',
  ],
  ['whole support shift', 'brep_sphere(5mm).brep_history_start().brep_move_face(0,[1mm,2mm,3mm],"carrier")'],
])('preserves direct feature history for %s', async (_name, expression) => {
  const result = await open(expression)
  expect(isDirectJournal(result.directJournal)).toBe(true)
  expect(result.directJournal?.events.length).toBeGreaterThan(0)
})

it('exports a native journal for the selected branch and reports its construction evidence', () => {
  const doc = {
    language: 'rush/nurbs-1',
    units: 'mm',
    parameters: [{ id: 'distance', value: 1.5 }],
    nodes: [
      { id: 'body', op: 'brep_box', min: [0, 0, 0], max: [10, 8, 6] },
      { id: 'start', op: 'brep_history_start', input: 'body' },
      { id: 'tall', op: 'brep_offset_face', input: 'start', face: 1, distance_mm: { param: 'distance' } },
      { id: 'recognize', op: 'brep_recognize_features', input: 'tall' },
      { id: 'display', op: 'brep_tessellate', input: 'recognize', segments: 4 },
    ],
    root: 'display',
  }
  expect(buildOwnNurbs(doc, { action: 'build' })).toMatchObject({
    report: {
      construction: {
        tall: { measurement: { report: { volumeAfterMm3: expect.closeTo(600, 6) } } },
        recognize: { measurement: { report: { history: { cursor: 1, steps: [{ id: 'tall' }] } } } },
      },
    },
  })
})

it('rejects stale snapshots even with recomputed outer SHA-256', async () => {
  const body = await mesh(record + '.brep_offset_face(1,1mm)')
  const a = body.nativeGeometry!
  const data = readNativeGeometryData(a) as { geometry: NurbsBrep; directJournal: DirectDocument }
  const altered = (changes: object) => ({
    ...body,
    nativeGeometry: createNativeGeometryArtifact(a.nodeId, a.kind, { ...data, ...changes }, JSON.parse(a.documentJson)),
  })
  expect(() => sceneMeshesToSolidDocument([altered({ directJournal: { ...data.directJournal, cursor: 0 } })])).toThrow()
  const row = { ...data.directJournal.events[0], digest: 'a'.repeat(64) }
  expect(() =>
    sceneMeshesToSolidDocument([altered({ directJournal: { ...data.directJournal, events: [row] } })]),
  ).toThrow()
})

it('refuses bad references, impossible operations, missing journals and incompatible quantities', async () => {
  for (const op of [
    'brep_history_checkout(0)',
    'brep_split_face(0,[0,5])',
    'brep_move_face(0,[0mm,0mm,1deg])',
    'brep_offset_face(1,1rad)',
    'brep_replace_support(0,"torus",[2mm])',
  ]) {
    await expect(mesh(box + '.' + op)).rejects.toThrow()
  }
})

it('keeps the placement of both the active body and the redo branch when entering Solid', async () => {
  const body = await mesh(record + '.brep_offset_face(1,1mm).brep_round_edge(0,1mm).brep_history_checkout(1)')
  const transform = new Float32Array([0, 0, 1, 2, 1, 0, 0, 3, 0, 1, 0, 4, 0, 0, 0, 1])
  const placed = sceneMeshesToSolidDocument([{ ...body, transform }]).bodies[0]!
  expect(isDirectJournal(placed.directJournal)).toBe(true)
  expect(placed.directJournal).toMatchObject({ cursor: 1, source: { kind: 'placed' } })
  const limits = (b: NurbsBrep) =>
    [0, 1, 2].map(i => {
      const x = b.vertices.map(v => v.point[i]!)
      return [Math.min(...x), Math.max(...x)]
    })
  const active = directHistory({ action: 'replay', document: placed.directJournal!, current: placed.brep! })
  const reset = directHistory({ action: 'undo', document: active.document, current: active.model })
  expect(limits(reset.model)).toEqual([
    [2, 8],
    [3, 13],
    [4, 12],
  ])
  const next = directHistory({ action: 'redo', document: active.document, current: active.model })
  expect(next.model.faces).toHaveLength(7)
  expect(limits(next.model)).toEqual(limits(active.model))
  expect(directHistory({ action: 'undo', document: next.document, current: next.model }).model).toEqual(placed.brep)
})

it('replays Bernstein edge laws authored in one Rush operation', async () => {
  const body = await open(record + '.brep_blend_edges([["round",8,[0.8mm,1.2mm,0.7mm]],["g2",9,5,[1.1mm],[1.4mm]]])')
  expect(isDirectJournal(body.directJournal)).toBe(true)
  const state = directHistory({ action: 'replay', document: body.directJournal!, current: body.brep! })
  expect(state.steps[0]?.report?.rails?.map(r => r.continuity).sort()).toEqual([1, 2])
  expect(state.model.faces).toHaveLength(8)
  expect(state.steps[0]?.edit).toMatchObject({
    kind: 'blend',
    edges: [
      { kind: 'round', radiiMm: [0.8, 1.2, 0.7] },
      { kind: 'g2', firstMm: [1.1], otherMm: [1.4] },
    ],
  })
})

it('opens and undoes a retained lightening cut with two skins authored in Rush', async () => {
  const body = await open(record + '.brep_lighten("grid","z",5mm,1mm,0.2mm,1mm,2mm,0.4mm,2,42,0.6)')
  const active = directHistory({ action: 'replay', current: body.brep!, document: body.directJournal! })
  expect(active.steps[0]?.edit).toMatchObject({ kind: 'lighten', axis: 'z', bottomMm: 1, topMm: 2, pattern: 'grid' })
  const n = active.model.bodies[0]!.innerShells.length
  expect(n).toBeGreaterThan(0)
  expect(active.steps[0]?.report).toMatchObject({ cutCount: n, closedCavities: n, through: false, depthMm: 3 })
  expect(
    directHistory({ action: 'undo', current: body.brep!, document: body.directJournal! }).model.faces,
  ).toHaveLength(6)
})
