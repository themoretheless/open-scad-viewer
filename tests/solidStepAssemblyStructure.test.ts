import 'fake-indexeddb/auto'
import { readFileSync } from 'node:fs'
import { beforeAll, describe, expect, it } from 'vitest'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from '../src/app/directModeling'
import { worldGroupPlacement } from '../src/app/directGroupPlacement'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createSolidInstance, resolveSolidInstances } from '../src/kernel/solidInstances'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { exportSolidStepOriginal, stepImportNotice } from '../src/kernel/solidStepExchange'
import { prepareSolidStepImport } from '../src/kernel/solidStepImport'
import { stepAssemblyLosses } from '../src/kernel/stepExportLosses'

const OUTER = [
  [0, -1, 0, 10],
  [1, 0, 0, 20],
  [0, 0, 1, 30],
  [0, 0, 0, 1],
]
const INNER = [
  [1, 0, 0, 5],
  [0, 0, -1, 0],
  [0, 1, 0, -7],
  [0, 0, 0, 1],
]
const COPY = [
  [0, 0, 1, 100],
  [1, 0, 0, 3],
  [0, 1, 0, -4],
  [0, 0, 0, 1],
]
const box = (id: string, name: string, size: [number, number, number]): DirectBody => {
  const brep = createBrepBox([1, 2, 3], size)
  const { positions, indices } = tessellateNurbsBrep(brep, 2)
  return { id, name, brep, mesh: { positions, indices } }
}
const bounds = ({ mesh }: DirectBody) =>
  [0, 1, 2].flatMap(axis => {
    const values = Array.from(mesh.positions).filter((_, i) => i % 3 === axis)
    return [Math.min(...values), Math.max(...values)]
  })
const near = (actual: readonly number[], expected: readonly number[]) => {
  expect(actual).toHaveLength(expected.length)
  actual.forEach((value, i) => expect(value).toBeCloseTo(expected[i]!, 7))
}

function scene(): DirectDocument {
  const plate = {
    ...box('plate', 'Пластина', [10, 20, 30]),
    group: 'Inner',
    material: { name: 'Red', color: '#ff0000' },
  }
  const document: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [plate, box('cap', 'Cap', [4, 5, 6])],
    groups: [
      { name: 'Inner', source: '', parent: 'Outer', matrix: INNER },
      { name: 'Outer', source: '', matrix: OUTER },
      { name: 'Empty', source: '' },
    ],
  }
  const next = createSolidInstance(document, 'plate', 'copy', COPY)
  const copy = next.bodies.at(-1)!
  copy.name = 'Second plate'
  copy.material = { name: 'Blue', color: '#0000ff' }
  delete copy.group
  return next
}

describe('an assembly comes back from STEP as an assembly', () => {
  beforeAll(() => warmGeometryKernel())

  const check = (restored: DirectDocument, source: DirectDocument) => {
    expect(restored.bodies.map(body => body.name).sort()).toEqual(source.bodies.map(body => body.name).sort())
    for (const expected of source.bodies) {
      const body = restored.bodies.find(item => item.name === expected.name)!
      near(bounds(body), bounds(expected))
      expect(body.brep!.bodies).toHaveLength(1)
      expect(body.group).toBe(expected.group)
      expect(body.material?.color).toBe(expected.material?.color)
    }
  }

  it('shows a cone with its tip and tells what was repaired', async () => {
    const text = readFileSync('crates/cad-step/tests/fixtures/cone-tip-ap242.step', 'utf8')
    const imported = await prepareSolidStepImport(text, emptyDirectDocument())
    expect(imported.document.bodies[0]!.mesh.indices.length).toBeGreaterThan(0)
    expect(stepImportNotice(emptyDirectDocument(), imported)).toEqual([
      'STEP: тел — 1, исправлено границ граней — 1, оригинал сохранён.',
      'STEP: bodies: 1, face boundaries repaired: 1, the original is saved.',
    ])
  })
  it('names left out surfaces, repaired boundaries and recomputed edges apart', () => {
    const document = { bodies: [{ brep: {} }] } as unknown as DirectDocument
    const repair = (action: 'capPole' | 'refitEdge') => ({
      entity: 1,
      curve: null,
      action,
      chartOrigin: null,
      agreementCells: 0,
    })
    const report = {
      trimRepairs: [repair('capPole'), repair('refitEdge'), repair('refitEdge')],
      metadataLoss: ['geometry.sheet_faces_left_out:12'],
    }
    expect(stepImportNotice(emptyDirectDocument(), { document, report })).toEqual([
      'STEP: тел — 1, не перенесено граней отдельных поверхностей — 12, исправлено границ граней — 1, файл грубее заявленной точности, рёбер и вершин пересчитано по граням — 2.',
      'STEP: bodies: 1, faces of separate surfaces left out: 12, face boundaries repaired: 1, the file is less accurate than it declares, edges and vertices recomputed from their faces: 2.',
    ])
  })
  it('keeps names, colours, groups, frames and the shared definition', async () => {
    const source = scene()
    const text = await exportSolidStepAssembly(source)
    expect(stepAssemblyLosses(source, text)).toEqual([])
    const imported = await prepareSolidStepImport(text, emptyDirectDocument())
    const { document, report, selected } = imported
    expect(stepImportNotice(emptyDirectDocument(), imported)).toEqual([
      'STEP: тел — 3, из них связанных копий — 1, групп — 3, оригинал сохранён.',
      'STEP: bodies: 3, linked copies among them: 1, groups: 3, the original is saved.',
    ])
    check(document, source)
    expect(report.occurrenceIdentities).toHaveLength(3)
    expect(document.bodies.some(body => body.id === selected)).toBe(true)
    expect(document.groups!.map(({ name, parent }) => [name, parent]).sort()).toEqual([
      ['Empty', undefined],
      ['Inner', 'Outer'],
      ['Outer', undefined],
    ])
    for (const name of ['Outer', 'Inner'])
      near(worldGroupPlacement(document.groups!, name).flat(), worldGroupPlacement(source.groups!, name).flat())
    expect(document.groups!.find(group => group.name === 'Empty')!.matrix).toBeUndefined()

    // The two plates are one definition: a longer first plate makes the second one longer too.
    const linked = document.bodies.filter(body => body.instance)
    expect(linked).toHaveLength(1)
    const original = document.bodies.find(body => body.id === linked[0]!.instance!.sourceId)!
    const [x0, x1, y0, y1, z0, z1] = bounds(original) as [number, number, number, number, number, number]
    const longer = { brep: createBrepBox([x0, y0, z0], [x1 + 7, y1, z1]) }
    const { positions, indices } = tessellateNurbsBrep(longer.brep, 2)
    const edited = resolveSolidInstances({
      ...document,
      bodies: document.bodies.map(body =>
        body === original ? { ...body, ...longer, mesh: { positions, indices } } : body,
      ),
    })
    const extents = (body: DirectBody) => {
      const [a, b, c, d, e, f] = bounds(body) as [number, number, number, number, number, number]
      return [b - a, d - c, f - e].sort((p, q) => p - q)
    }
    near(
      extents(edited.bodies.find(body => body.instance)!),
      [x1 + 7 - x0, y1 - y0, z1 - z0].sort((p, q) => p - q),
    )

    // A second trip changes nothing.
    const again = await prepareSolidStepImport(await exportSolidStepAssembly(document), emptyDirectDocument())
    check(again.document, source)
  })

  it('keeps group names unique next to the current scene', async () => {
    const source = scene()
    const { document } = await prepareSolidStepImport(await exportSolidStepAssembly(source), source)
    expect(document.bodies).toHaveLength(6)
    expect(document.groups!.map(group => group.name).sort()).toEqual([
      'Empty',
      'Empty (2)',
      'Inner',
      'Inner (2)',
      'Outer',
      'Outer (2)',
    ])
    expect(document.groups!.find(group => group.name === 'Inner (2)')!.parent).toBe('Outer (2)')
  })

  it('opens an assembly beyond the size of one model by its parts', async () => {
    const source = scene()
    for (let i = 0; i < 900; i++) {
      const original = source.bodies.find(body => body.id === (i % 3 ? 'plate' : 'cap'))!
      const copy: DirectBody = {
        ...original,
        id: `extra-${i}`,
        name: `Extra ${i}`,
        material: { name: 'Extra', color: i % 2 ? '#00ff00' : '#ffff00' },
        instance: {
          sourceId: original.id,
          matrix: [
            [0, -1, 0, 200 + (i % 30) * 50],
            [1, 0, 0, Math.floor(i / 30) * 50],
            [0, 0, 1, i],
            [0, 0, 0, 1],
          ],
        },
      }
      if (i % 5) delete copy.group
      else copy.group = 'Inner'
      source.bodies.push(copy)
    }
    const placed = resolveSolidInstances(source)
    const text = await exportSolidStepAssembly(source)
    const imported = await prepareSolidStepImport(text, emptyDirectDocument())
    check(imported.document, placed)
    expect(imported.document.bodies.filter(body => !body.instance)).toHaveLength(2)
    expect(stepImportNotice(emptyDirectDocument(), imported)[0]).toBe(
      'STEP: тел — 903, из них связанных копий — 901, групп — 3, сборка велика для одной модели, поэтому открыта по деталям, оригинал сохранён.',
    )
    // The original is the file itself, not the model of an earlier import.
    expect(await exportSolidStepOriginal()).toBe(text)
  }, 120_000)
  it('writes frames without linked copies and names a scaled frame as a loss', async () => {
    const source = scene()
    source.bodies = source.bodies.filter(body => !body.instance)
    expect(stepAssemblyLosses(source, await exportSolidStepAssembly(source))).toEqual([])
    source.groups![1]!.matrix = OUTER.map((row, i) => (i < 3 ? row.map((v, c) => (c < 3 ? v * 2 : v)) : row))
    const text = await exportSolidStepAssembly(source)
    expect(stepAssemblyLosses(source, text)).toEqual([{ kind: 'group-frame', names: ['Outer'] }])
    const { document } = await prepareSolidStepImport(text, emptyDirectDocument())
    check(document, source)
  })

  it.each([
    ['AP214', "'AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'"],
    ['AP203', "'CONFIG_CONTROL_DESIGN'"],
  ])('reads the same tree from %s', async (_, schema) => {
    const source = scene()
    const text = (await exportSolidStepAssembly(source)).replace(/(FILE_SCHEMA\(\()'(?:[^']|'')*'/, `$1${schema}`)
    const { document } = await prepareSolidStepImport(text, emptyDirectDocument())
    check(document, source)
    expect(document.bodies.filter(body => body.instance)).toHaveLength(1)
  })

  it('imports the parts without groups when the file has more of them than a scene holds', async () => {
    const source = scene()
    source.groups = Array.from({ length: 40 }, (_, i) => ({ name: `G${i}`, source: '' }))
    source.bodies.forEach((body, i) => (body.group = `G${i}`))
    const text = await exportSolidStepAssembly(source)
    const imported = await prepareSolidStepImport(text, source)
    expect(imported.document.bodies).toHaveLength(6)
    expect(imported.document.groups).toHaveLength(40)
    expect(imported.document.bodies.slice(3).some(body => body.group)).toBe(false)
    expect(stepImportNotice(source, imported)[1]).toContain('too many groups, they were left out')
  })
})
