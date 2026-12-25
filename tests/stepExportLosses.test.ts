import { expect, it } from 'vitest'
import { cadRoadmapParts } from '../benchmarks/cad-roadmap-fixtures'
import type { DirectBody, DirectDocument } from '../src/app/directModeling'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { stepAssemblyLosses, stepBodyLosses } from '../src/kernel/stepExportLosses'

const source = (): DirectBody => {
  const { group: _group, material: _material, ...body } = cadRoadmapParts()[0]!.body
  return body
}
const placed = (row: number[]) => [row, [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]
const linked = (row = [1, 0, 0, 100]) => {
  const body = source()
  return createSolidInstance({ version: 1, sketches: [], bodies: [body] }, body.id, "copy'1", placed(row))
}
const losses = async (document: DirectDocument) => {
  const text = await exportSolidStepAssembly({ ...document, sketches: [], curves: [], surfaces: [] })
  return stepAssemblyLosses(document, text)
}

it('asks nothing when the assembly keeps its shared part, groups and colours', async () => {
  const document = linked()
  document.groups = [{ name: 'Pair', source: '' }]
  document.bodies[1]!.group = 'Pair'
  document.bodies[1]!.material = { name: 'Синий', color: '#0000ff' }
  expect(await losses(document)).toEqual([])
})

it('names copies that the writer had to make independent', async () => {
  // A shear has no rigid placement, so the writer falls back to separate bodies.
  const document = linked([1, 0.5, 0, 100])
  expect(await losses(document)).toEqual([{ kind: 'shared-definition', names: [document.bodies[1]!.name] }])
})

it('lists drawings, scaled group axes, finish and data of the imported file', async () => {
  const document = linked()
  const [body] = document.bodies
  body!.material = { name: 'Glass', color: '#ffffff', opacity: 0.4, roughness: 0.1 }
  body!.group = 'Turned'
  document.groups = [{ name: 'Turned', source: 'cube(1);', matrix: placed([2, 0, 0, 5]) }]
  document.sketches = [{ id: 's', name: 'Contour', points: [], closed: false }]
  document.interchange = {
    step: { route: 'retained-ap242-brep', retained: true },
  } as unknown as DirectDocument['interchange'] & object
  expect(await losses(document)).toEqual([
    { kind: 'opacity', names: [body!.name] },
    { kind: 'surface-finish', names: [body!.name] },
    { kind: 'group-frame', names: ['Turned'] },
    { kind: 'drawing', names: ['Contour'] },
    { kind: 'retained-data', names: ['AP242'] },
    { kind: 'history', names: ['Turned'] },
  ])
})

it('reports what a single body leaves behind, but not its history alone', () => {
  const document = linked()
  const [body, copy] = document.bodies
  expect(stepBodyLosses(document, copy!)).toEqual([{ kind: 'shared-definition', names: [copy!.name] }])
  expect(stepBodyLosses(document, body!)).toHaveLength(1)
  const alone = { ...source(), featureHistory: {} } as DirectBody
  const single: DirectDocument = { version: 1, sketches: [], bodies: [alone] }
  expect(stepBodyLosses(single, alone)).toEqual([])
  const grouped = { ...alone, group: 'Rotor' }
  expect(stepBodyLosses(single, grouped).map(loss => loss.kind)).toEqual(['group', 'history'])
})
