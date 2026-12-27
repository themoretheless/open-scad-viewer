import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { emptyDirectDocument } from '../src/app/directModeling'
import { exportSolidStepOriginal, exportSolidStepCurrent } from '../src/kernel/solidStepExchange'
import { prepareSolidStepImport } from '../src/kernel/solidStepImport'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import * as store from '../src/kernel/cadStepIndexedDb'
import * as kernel from '../src/kernel/geometry/kernel'
import { watchKernel } from '../src/kernel/geometry/kernelWatch'
import { pushPullFace, solidTopology } from '../src/app/directSolidTools'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'

const source = readFileSync(new URL('./fixtures/step-v6/self-authored-ap242-assembly.step', import.meta.url), 'utf8')
beforeEach(() => vi.stubGlobal('indexedDB', new IDBFactory()))
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

it('preserves standalone surface shells when editing another assembly component', async () => {
  const document = emptyDirectDocument()
  for (let i = 0; i < 3; i++) {
    const brep = createBrepBox([i * 10, 0, 0], [i * 10 + 2, 2, (i + 1) * 2])
    document.bodies.push({ id: 'part-' + i, name: 'Part ' + i, brep, mesh: tessellateNurbsBrep(brep, 2) })
  }
  const imported = importStepForWorkbench(await exportSolidStepAssembly(document))
  const body = imported.bodies[0]!,
    brep = body.brep!
  const surface = brep.bodies.pop()!
  brep.topologyIds!.bodies.pop()
  brep.shells[surface.outerShell].closed = false
  body.mesh = tessellateNurbsBrep(brep, 2)
  const before = JSON.stringify(body)
  const face = solidTopology(body.mesh).faces.findIndex(f => f.normal[2] > 0.99 && Math.abs(f.center[2] - 4) < 1e-8)
  expect(face).toBeGreaterThanOrEqual(0)
  const result = pushPullFace(body, face, 1)
  expect(JSON.stringify(body)).toBe(before)
  expect(result.brep!.bodies).toHaveLength(2)
  expect(result.brep!.shells).toHaveLength(3)
  for (const [i, vertex] of brep.vertices.entries())
    if (vertex.point[0] >= 20) {
      const id = brep.topologyIds!.vertices[i],
        j = result.brep!.topologyIds!.vertices.indexOf(id)
      expect(j).toBeGreaterThanOrEqual(0)
      expect(result.brep!.vertices[j]).toEqual(vertex)
    }
  expect(result.brep!.topologyIds!.shells).toContain(brep.topologyIds!.shells[surface.outerShell])
  expect(result.brep!.shells.filter(s => !s.closed)).toHaveLength(1)
})

it('edits one mixed-unit product component and retains the original STEP', async () => {
  const text = readFileSync(
    new URL('./fixtures/step-v6/self-authored-mixed-unit-product-assembly.step', import.meta.url),
    'utf8',
  )
  const imported = await prepareSolidStepImport(text, emptyDirectDocument())
  expect(imported.document.bodies.map(item => item.brep!.bodies.length)).toEqual([1, 1])
  const body = imported.document.bodies.find(
      item => Math.abs(Math.max(...item.brep!.vertices.map(v => v.point[2])) - 101.6) < 1e-7,
    )!,
    before = JSON.stringify(body)
  const top = solidTopology(body.mesh).faces.findIndex(
    face => face.normal[2] > 0.99 && Math.abs(face.center[2] - 101.6) < 1e-7,
  )
  expect(top).toBeGreaterThanOrEqual(0)
  const edited = pushPullFace(body, top, 1)
  expect(JSON.stringify(body)).toBe(before)
  expect(edited.id).toBe(body.id)
  expect(edited.brep!.topologyIds!.bodies).toEqual(body.brep!.topologyIds!.bodies)
  expect(Math.max(...edited.brep!.vertices.map(v => v.point[2]))).toBeCloseTo(102.6, 8)
  expect(await exportSolidStepOriginal()).toBe(text)
  const exported = await exportSolidStepCurrent(edited)
  const back = await prepareSolidStepImport(exported, emptyDirectDocument())
  expect(back.document.bodies[0]!.brep!.bodies).toHaveLength(1)
  expect(Math.max(...back.document.bodies[0]!.brep!.vertices.map(v => v.point[2]))).toBeCloseTo(102.6, 8)
})

it('prepares independent editable bodies while retaining the exact original graph', async () => {
  const before = emptyDirectDocument(),
    copy = structuredClone(before)
  const imported = await prepareSolidStepImport(source, before)
  expect(before).toEqual(copy)
  // Its placements are not tied to product occurrences, so there is no tree to take apart.
  expect(imported.document.bodies.map(body => body.brep!.bodies.length)).toEqual([3])
  expect(imported.report.occurrenceIdentities).toHaveLength(3)
  expect(imported.document.interchange?.step?.retained).toBe(true)
  imported.document.bodies[0]!.mesh.positions[0] = 999
  expect(await exportSolidStepOriginal()).toBe(source)
})

it('checks whole-scene capacity before replacing a saved original', async () => {
  const imported = await prepareSolidStepImport(source, emptyDirectDocument())
  const full = {
    ...emptyDirectDocument(),
    bodies: Array.from({ length: 200 }, (_, i) => ({ ...imported.document.bodies[0]!, id: String(i) })),
  }
  const save = vi.spyOn(store, 'saveProjectStepModel')
  await expect(prepareSolidStepImport(source, full)).rejects.toThrow('Invalid direct modeling document')
  expect(save).not.toHaveBeenCalled()
  expect(await exportSolidStepOriginal()).toBe(source)
})

it('does not return an addition if durable persistence fails', async () => {
  const before = emptyDirectDocument()
  vi.spyOn(store, 'saveProjectStepModel').mockRejectedValue(new Error('quota exceeded'))
  await expect(prepareSolidStepImport(source, before)).rejects.toThrow('quota exceeded')
  expect(before).toEqual(emptyDirectDocument())
  expect(await store.loadProjectStepModel()).toBeUndefined()
})

it('refuses an absent original and preserves the previous one after a bad import', async () => {
  await expect(exportSolidStepOriginal()).rejects.toThrow('No saved AP242 original')
  await prepareSolidStepImport(source, emptyDirectDocument())
  await expect(prepareSolidStepImport('not STEP', emptyDirectDocument())).rejects.toThrow()
  expect(await exportSolidStepOriginal()).toBe(source)
})

it('waits for kernel readiness before it reads the file', async () => {
  await kernel.warmGeometryKernel()
  let release!: () => void
  const pending = new Promise<void>(resolve => {
    release = resolve
  })
  vi.spyOn(kernel, 'warmGeometryKernel').mockReturnValue(pending)
  const save = vi.spyOn(store, 'saveProjectStepModel')
  const importing = prepareSolidStepImport(source, emptyDirectDocument())
  await Promise.resolve()
  expect(save).not.toHaveBeenCalled()
  release()
  expect((await importing).document.bodies).toHaveLength(1)
  expect(save).toHaveBeenCalledOnce()
})

it('leaves the original of the project as it is when asked to', async () => {
  await prepareSolidStepImport(source, emptyDirectDocument())
  const other = await exportSolidStepCurrent({
    id: 'box',
    name: 'Box',
    brep: createBrepBox([0, 0, 0], [1, 2, 3]),
    mesh: { positions: [], indices: [] },
  })
  const imported = await prepareSolidStepImport(other, emptyDirectDocument(), { keepOriginal: false })
  expect(imported).toMatchObject({ originalFile: false, selected: imported.document.bodies[0]!.id })
  expect(await exportSolidStepOriginal()).toBe(source)
})

it('tells one growing percentage from reading the file to its display and its saving', async () => {
  const told: number[] = []
  const release = watchKernel((_stage, percent) => told.push(percent) > 0)
  try {
    await prepareSolidStepImport(source, emptyDirectDocument())
  } finally {
    release()
  }
  const grown = told.filter((percent, i) => told.slice(0, i).every(before => before < percent))
  expect(grown[0]).toBe(0)
  expect(grown.length).toBeGreaterThan(5)
  expect(grown.at(-1)).toBeGreaterThanOrEqual(93)
})

it('does not access retained native data before warm-up and recovers after failure', async () => {
  await prepareSolidStepImport(source, emptyDirectDocument())
  const load = vi.spyOn(store, 'loadProjectStepModel')
  const warm = vi.spyOn(kernel, 'warmGeometryKernel').mockRejectedValueOnce(Error('warm failed'))
  await expect(exportSolidStepOriginal()).rejects.toThrow('warm failed')
  expect(load).not.toHaveBeenCalled()
  let release!: () => void
  warm.mockReturnValueOnce(
    new Promise<void>(resolve => {
      release = resolve
    }),
  )
  const exporting = exportSolidStepOriginal()
  await Promise.resolve()
  expect(load).not.toHaveBeenCalled()
  release()
  expect(await exporting).toBe(source)
  expect(load).toHaveBeenCalledOnce()
})

it('exports current edited B-rep geometry rather than its retained STEP source', async () => {
  const { createBrepBox, transformNurbsBrep, tessellateNurbsBrep } = await import('../src/kernel/geometry/brep')
  const { importDirectStepV9 } = await import('../src/kernel/cadNurbsStep')
  const brep = transformNurbsBrep(createBrepBox([0, 0, 0], [2, 3, 4]), [
    [2, 0, 0, 5],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ])
  const mesh = tessellateNurbsBrep(brep)
  const text = await exportSolidStepCurrent({ id: 'edited', name: 'Edited', brep, mesh })
  const imported = importDirectStepV9(text)
  const xs = imported.model.vertices.map(v => v.point[0])
  expect(Math.min(...xs)).toBeCloseTo(5)
  expect(Math.max(...xs)).toBeCloseTo(9)
  await expect(exportSolidStepCurrent({ id: 'mesh', name: 'Mesh', mesh })).rejects.toThrow('exact B-rep')
})

it.each([
  ['bracket', 7150, 22],
  ['enclosure', 7680, 22],
  ['flange', 3000 * Math.PI, 8],
] as const)(
  'imports, edits and re-exports the current %s STEP',
  async (name, volume, height) => {
    const { pushPullFace, solidTopology } = await import('../src/app/directSolidTools')
    const { analyzeNurbsBrep, inspectNurbsBrep } = await import('../src/kernel/geometry/brep')
    const text = readFileSync(
      new URL(`../docs/qualification/cad-roadmap-2026-09-28/cap-step-exchange/${name}.step`, import.meta.url),
      'utf8',
    )
    const initial = emptyDirectDocument(),
      before = structuredClone(initial)
    const imported = await prepareSolidStepImport(text, initial)
    expect(initial).toEqual(before)
    expect(imported.document.bodies).toHaveLength(1)
    const body = imported.document.bodies[0]
    const faces = solidTopology(body.mesh).faces
    const top = faces
      .map((face, index) => ({ face, index }))
      .filter(({ face }) => face.normal[2] > 0.99)
      .sort((a, b) => b.face.center[2] - a.face.center[2])[0].index
    const edited = pushPullFace(body, top, 1)
    expect(edited.id).toBe(body.id)
    expect(inspectNurbsBrep(edited.brep!).topologyValid).toBe(true)
    expect(analyzeNurbsBrep(edited.brep!).signedVolumeMm3).toBeCloseTo(volume, 4)
    const output = await exportSolidStepCurrent(edited)
    expect(output).not.toBe(text)
    const restored = await prepareSolidStepImport(output, emptyDirectDocument())
    const result = restored.document.bodies[0].brep!
    expect(inspectNurbsBrep(result).topologyValid).toBe(true)
    expect(analyzeNurbsBrep(result).signedVolumeMm3).toBeCloseTo(volume, 4)
    expect(Math.max(...result.vertices.map(v => v.point[2]))).toBeCloseTo(height, 6)
  },
  60000,
)
