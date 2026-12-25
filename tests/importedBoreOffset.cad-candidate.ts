import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { exportRetainedStepForWorkbench, importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { analyzeNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep/core'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import { cylindricalDiameter } from '../src/features/directModeler/diameterEdit'
import { retainedFaceBinding } from '../src/features/directModeler/useRetainedFaceSelection'

beforeAll(async () => {
  await warmGeometryKernel()
})

const plate = (suffix = '') =>
  importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/offset-bore' + suffix + '-ap214.step', 'utf8'))
    .retainedModel!

function resize(model: NurbsBrep, distanceMm: number) {
  const wall = model.faces.flatMap(({ surface }, i) =>
    (surface.degreeU > 1 || surface.degreeV > 1) && surface.controlPoints.every(row => row.every(p => p[0] < 30))
      ? [i]
      : [],
  )
  expect(wall).toHaveLength(1)
  return directEditInWorker({
    action: 'edit',
    model,
    id: 'imported',
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'resize',
        edit: { kind: 'offset', scope: 'strict', face: wall[0]!, distanceMm },
      },
    },
  })
}

function verify(model: NurbsBrep, radius: number) {
  expect(model.bodies).toHaveLength(1)
  expect(model.faces).toHaveLength(7)
  const mass = analyzeNurbsBrep(model)
  const cut = 12 * Math.PI * radius ** 2
  expect(mass.signedVolumeMm3).toBeCloseTo(48000 - cut, 4)
  expect(mass.centroid[0]).toBeCloseTo((48000 * 40 - cut * 20) / (48000 - cut), 6)
}

it('resizes an AP214 bore, replays history, then edits its returned AP242 solid a second time', async () => {
  const model = plate()
  verify(model, 4)
  const first = await resize(model, 1)
  verify(first.model, 5)
  expect(first.model.topologyIds).toEqual(model.topologyIds)
  const undo = await directEditInWorker({
    action: 'edit',
    id: 'imported',
    model: first.model,
    journal: first.document,
    command: { action: 'undo' },
  })
  expect(undo.model).toEqual(model)
  const redo = await directEditInWorker({
    action: 'edit',
    id: 'imported',
    model: undo.model,
    journal: undo.document,
    command: { action: 'redo' },
  })
  expect(redo.resultHash).toBe(first.resultHash)
  const restored = await directEditInWorker({ action: 'open', journal: JSON.parse(JSON.stringify(redo.document)) })
  expect(restored.model).toEqual(first.model)
  const copy = importStepForWorkbench(exportRetainedStepForWorkbench(restored.model, undefined).text)
  expect(copy.report.route).toBe('retained-ap242-brep')
  expect(copy.retainedModel!.topologyIds).toEqual(model.topologyIds)
  verify(copy.retainedModel!, 5)
  const second = await resize(copy.retainedModel!, -1)
  verify(second.model, 4)
  verify(model, 4)
})

it('reads the imported bore diameter for the Solid dimension editor', () => {
  const imported = importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8'))
  const model = imported.retainedModel!
  const diameters = model.faces
    .map(face => cylindricalDiameter(face.surface))
    .filter((value): value is number => value !== undefined)
  expect(diameters).toContainEqual(expect.closeTo(8, 9))
  expect(diameters).toHaveLength(1)
  expect(retainedFaceBinding(imported.bodies[0])).not.toBeNull()
})

it('rejects a touching, crossing or swallowed adjacent hole before returning a preview', async () => {
  const pair = plate('-pair')
  const before = structuredClone(pair)
  const valid = await resize(pair, 5)
  expect(analyzeNurbsBrep(valid.model).signedVolumeMm3).toBeCloseTo(48000 - 12 * Math.PI * (81 + 4), 4)
  for (const delta of [6, 7, 11]) {
    await expect(resize(pair, delta)).rejects.toMatchObject({ code: 'BREP_OFFSET_UNSUPPORTED' })
  }
  expect(pair).toEqual(before)
})
