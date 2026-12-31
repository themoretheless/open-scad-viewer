import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { exportRetainedStepForWorkbench, importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { analyzeNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep/core'
import type { DirectDocument, EditCommand } from '../src/kernel/directEditPreview'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import { cylindricalDiameter, diameterOffsetMm } from '../src/features/directModeler/diameterEdit'

beforeAll(async () => {
  await warmGeometryKernel()
})

const volume = (model: NurbsBrep) => analyzeNurbsBrep(model).signedVolumeMm3
const step = (model: NurbsBrep, journal: DirectDocument | undefined, command: EditCommand) =>
  directEditInWorker({ action: 'edit', id: 'outside', model, ...(journal ? { journal } : {}), command })

// Radius changes of the bores are worked out by hand in crates/cad-step/tests/outside_parts_step.rs.
const parts = [
  { file: 'crates/cad-step/tests/fixtures/nist-ftc-11-ap203.stp', face: 0, diameter: 32, next: 31, added: 350.5333 },
  {
    file: 'tests/fixtures/step-occt/M4-elbow.step',
    face: 4,
    diameter: undefined,
    next: 7,
    added: Math.PI * (16 - 3.5 ** 2) * (70 + 7.5 * Math.PI),
  },
]

for (const part of parts)
  it(`changes a bore of ${part.file}, keeps it in the history and returns it as STEP`, async () => {
    const model = importStepForWorkbench(readFileSync(part.file, 'utf8')).retainedModel!
    const shown = cylindricalDiameter(model.faces[part.face]!.surface)
    if (part.diameter) expect(shown).toBeCloseTo(part.diameter, 6)
    const distanceMm = diameterOffsetMm(shown ?? 8, part.next)
    const before = volume(model)
    const done = await step(model, undefined, {
      action: 'commit',
      change: { type: 'append', id: 'bore', edit: { kind: 'offset', scope: 'local', face: part.face, distanceMm } },
    })
    expect(volume(done.model) - before).toBeCloseTo(part.added, 2)
    const undone = await step(done.model, done.document, { action: 'undo' })
    expect(undone.model).toEqual(model)
    const redone = await step(undone.model, undone.document, { action: 'redo' })
    expect(redone.resultHash).toBe(done.resultHash)
    const reopened = await directEditInWorker({
      action: 'open',
      journal: JSON.parse(JSON.stringify(redone.document)) as DirectDocument,
    })
    expect(reopened.model).toEqual(done.model)
    const copy = importStepForWorkbench(exportRetainedStepForWorkbench(reopened.model).text)
    expect(copy.report.route).toBe('retained-ap242-brep')
    expect(copy.retainedModel!.faces).toHaveLength(model.faces.length)
    expect(volume(copy.retainedModel!)).toBeCloseTo(volume(done.model), 4)
  })
