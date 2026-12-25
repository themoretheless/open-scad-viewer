import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { analyzeNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep/core'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import type { DirectDocument, DirectEditPreview, EditCommand } from '../src/kernel/directEditPreview'
import { isDirectJournal } from '../src/app/directJournal'
import { cylindricalDiameter } from '../src/features/directModeler/diameterEdit'

beforeAll(async () => {
  await warmGeometryKernel()
})

function loadM1(): { model: NurbsBrep; boreFace: number } {
  const imported = importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8'))
  const model = imported.retainedModel!
  const walls = model.faces.flatMap(({ surface }, index) => (cylindricalDiameter(surface) !== undefined ? [index] : []))
  expect(walls).toHaveLength(1)
  return { model, boreFace: walls[0]! }
}

function runEdit(state: { model: NurbsBrep; document?: DirectDocument }, command: EditCommand) {
  return directEditInWorker({
    action: 'edit',
    id: 'm1',
    model: state.model,
    ...(state.document ? { journal: state.document } : {}),
    command,
  })
}

it('replays 20 M1 edits with suppress/resume, revise, dependencies, abort safety and reload hash parity', async () => {
  const { model: initial, boreFace } = loadM1()
  const boreFaceId = initial.topologyIds!.faces[boreFace]!
  let state: Pick<DirectEditPreview, 'model' | 'document' | 'resultHash' | 'steps'> = {
    model: initial,
    resultHash: '',
    steps: [],
  }
  const deltas = [
    0.25, 0.25, -0.25, 0.5, -0.25, 0.25, 0.25, -0.5, 0.25, 0.25, 0.25, -0.25, 0.5, -0.5, 0.25, 0.25, -0.25, 0.25, 0.25,
    -0.25,
  ]
  expect(deltas).toHaveLength(20)
  for (let i = 0; i < deltas.length; i++) {
    const id = `step_${i + 1}`
    const dependsOn = i > 0 ? [`step_${i}`] : []
    state = await runEdit(state, {
      action: 'commit',
      change: {
        type: 'append',
        id,
        dependsOn,
        edit: { kind: 'offset', scope: 'strict', face: boreFaceId, distanceMm: deltas[i]! },
      },
    })
  }
  expect(state.document!.events).toHaveLength(20)
  const expectedNetDelta = deltas.reduce((sum, d) => sum + d, 0)
  const expectedRadius = 4 + expectedNetDelta
  const expectedVolume = 48000 - 12 * Math.PI * expectedRadius ** 2
  expect(analyzeNurbsBrep(state.model).signedVolumeMm3).toBeCloseTo(expectedVolume, 4)

  // Suppress and resume an intermediate step (note: step_11 depends on step_10, so pick step_20 with no dependents,
  // and revise step_20 independently so dependency constraints stay strict).
  const beforePause = state
  const paused = await runEdit(state, {
    action: 'commit',
    change: { type: 'suppress', id: 'step_20', suppressed: true },
  })
  expect(paused.steps.find(s => s.id === 'step_20')?.suppressed).toBe(true)
  expect(analyzeNurbsBrep(paused.model).signedVolumeMm3).toBeCloseTo(
    48000 - 12 * Math.PI * (expectedRadius - deltas[19]!) ** 2,
    4,
  )

  const resumed = await runEdit(paused, {
    action: 'commit',
    change: { type: 'suppress', id: 'step_20', suppressed: false },
  })
  expect(resumed.resultHash).toBe(beforePause.resultHash)

  // Revise step_20 from -0.25 to +0.25 (+0.5 net radius delta vs original 20 steps).
  const revised = await runEdit(resumed, {
    action: 'commit',
    change: {
      type: 'revise',
      id: 'step_20',
      edit: { kind: 'offset', scope: 'strict', face: boreFaceId, distanceMm: 0.25 },
    },
  })
  const revisedRadius = expectedRadius + 0.5
  expect(analyzeNurbsBrep(revised.model).signedVolumeMm3).toBeCloseTo(48000 - 12 * Math.PI * revisedRadius ** 2, 4)

  // Cancel during request leaves the previous journal/model untouched and accepts a fresh edit.
  const beforeAbort = JSON.stringify(revised.document)
  const controller = new AbortController()
  controller.abort()
  await expect(
    directEditInWorker(
      {
        action: 'edit',
        id: 'm1',
        model: revised.model,
        journal: revised.document,
        command: {
          action: 'commit',
          change: {
            type: 'append',
            id: 'aborted_step',
            edit: { kind: 'offset', scope: 'strict', face: boreFaceId, distanceMm: 0.5 },
          },
        },
      },
      controller.signal,
    ),
  ).rejects.toThrow()
  expect(JSON.stringify(revised.document)).toBe(beforeAbort)

  // Reload serialized journal and verify exact resultHash, volume, face count, and step links.
  const reloadedJson = JSON.parse(JSON.stringify(revised.document))
  expect(isDirectJournal(reloadedJson)).toBe(true)
  const reopened = await directEditInWorker({ action: 'open', journal: reloadedJson })
  expect(reopened.resultHash).toBe(revised.resultHash)
  expect(reopened.model.faces).toHaveLength(7)
  expect(analyzeNurbsBrep(reopened.model).signedVolumeMm3).toBeCloseTo(48000 - 12 * Math.PI * revisedRadius ** 2, 4)
  expect(reopened.steps.map(s => ({ id: s.id, dependsOn: s.dependsOn }))).toEqual(
    revised.steps.map(s => ({ id: s.id, dependsOn: s.dependsOn })),
  )
  // Verify the chain still accepts a new edit after reload.
  const afterReload = await runEdit(reopened, {
    action: 'commit',
    change: {
      type: 'append',
      id: 'after_reload',
      dependsOn: ['step_20'],
      edit: { kind: 'offset', scope: 'strict', face: boreFaceId, distanceMm: -0.5 },
    },
  })
  expect(analyzeNurbsBrep(afterReload.model).signedVolumeMm3).toBeCloseTo(48000 - 12 * Math.PI * expectedRadius ** 2, 4)
}, 120_000)
