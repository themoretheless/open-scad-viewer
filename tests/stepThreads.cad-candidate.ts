import { beforeAll, describe, expect, it } from 'vitest'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from '../src/app/directModeling'
import { importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { drawingJournals } from '../src/kernel/drawingThreads'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { executeRetainedCad, type StepExportRequest } from '../src/kernel/retainedCad'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { stepAssemblyLosses } from '../src/kernel/stepExportLosses'
import { bodyOf, threadedPlate } from './support/threadedPlate'

const step = async (request: StepExportRequest) =>
  ((await executeRetainedCad({ kind: 'stepExport', request })) as { text: string }).text
const designations = (text: string) =>
  [...text.matchAll(/DESCRIPTIVE_REPRESENTATION_ITEM\('Thread','([^']*)'\)/g)].map(([, value]) => value)
const plain = [
  [1, 0, 0, 0],
  [0, 1, 0, 40],
  [0, 0, 1, 0],
  [0, 0, 0, 1],
]
const scaled = plain.map((row, i) => row.map((value, j) => (i === j && i < 3 ? 2 : value)))
const M8 = 'M8\\X2\\00D7\\X0\\1.25',
  M6 = 'M6\\X2\\00D7\\X0\\1-LH'

describe('threads in STEP', () => {
  let plate: DirectBody
  let document: DirectDocument
  beforeAll(async () => {
    await warmGeometryKernel()
    plate = bodyOf(threadedPlate())
    document = { ...emptyDirectDocument(), bodies: [plate] }
  })

  it('names the thread on the walls of each hole of a body', async () => {
    const [journal] = drawingJournals(document, [plate])
    const text = await step({ scope: 'body', body: plate, units: 'in', journal: journal! })
    expect(designations(text)).toEqual([M8, M8, M6])
    const lengths = [...text.matchAll(/'Thread length',LENGTH_MEASURE\(([^)]*)\)/g)].map(([, value]) => Number(value))
    expect(lengths.map(value => Math.round(value * 25.4 * 1e9) / 1e9)).toEqual([12, 12, 7])
    // Each group holds the four quarters of its drilled cylinder.
    const groups = [...text.matchAll(/SET_REPRESENTATION_ITEM\(([^)]*)\)/g)].map(([, faces]) => faces!.split(','))
    expect(groups.map(faces => faces.length)).toEqual([4, 4, 4])
    const back = importDirectStepV9(text)
    expect(back.model.faces).toHaveLength(plate.brep!.faces.length)
    // Without a journal the same body is written as before.
    expect(designations(await step({ scope: 'body', body: plate }))).toEqual([])
  })

  it('writes the threads of a shared definition once', async () => {
    const text = await step({ scope: 'assembly', document: createSolidInstance(document, 'plate', 'copy', plain) })
    expect(text.match(/=MANIFOLD_SOLID_BREP\(/g)).toHaveLength(1)
    expect(designations(text)).toEqual([M8, M8, M6])
  })

  it('keeps them in separate products and leaves them out of a scaled copy', async () => {
    expect(designations(await step({ scope: 'assembly', document }))).toEqual([M8, M8, M6])
    const resized = createSolidInstance(document, 'plate', 'copy', scaled)
    const text = await step({ scope: 'assembly', document: resized })
    expect(designations(text)).toEqual([M8, M8, M6])
    const lost = stepAssemblyLosses(resized, text).find(({ kind }) => kind === 'thread')
    expect(lost?.names).toEqual([resized.bodies[1]!.name])
  })
})
