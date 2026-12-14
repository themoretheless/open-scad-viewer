import { expect, it } from 'vitest'
import { DOCUMENT_LENGTH_UNITS, MM_PER_UNIT, type DocumentLengthUnit } from '../src/app/documentUnits'
import { exportDirectStepV9, importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { createSolidInstance, detachSolidInstances } from '../src/kernel/solidInstances'

const marker = {
  mm: 'SI_UNIT(.MILLI.,.METRE.)',
  cm: 'SI_UNIT(.CENTI.,.METRE.)',
  m: 'SI_UNIT($,.METRE.)',
  in: "CONVERSION_BASED_UNIT('INCH',",
}
const box = () => createBrepBox([-25.4, 10, 20], [25.4, 12, 24])
const points = (text: string, dim: number) =>
  [...text.matchAll(/^#\d+=CARTESIAN_POINT\('',\(([^)]+)\)\);/gm)]
    .map(m => m[1]!.split(',').map(Number))
    .filter(p => p.length === dim)

it.each(DOCUMENT_LENGTH_UNITS)('exports a B-rep in %s and preserves all parameter curves and tolerances', unit => {
  const model = box()
  const original = structuredClone(model)
  const mm = exportDirectStepV9(model)
  const result = exportDirectStepV9(model, unit)
  if (unit === 'mm') expect(result).toEqual(mm)
  expect(result.text).toContain(marker[unit])
  const uv = points(mm.text, 2)
  expect(uv.length).toBeGreaterThan(0)
  expect(points(result.text, 2)).toEqual(uv)
  expect(points(result.text, 3)).toEqual(points(mm.text, 3).map(p => p.map(x => x / MM_PER_UNIT[unit])))
  const restored = importDirectStepV9(result.text).model
  expect(restored.toleranceMm).toBeCloseTo(model.toleranceMm, 15)
  expect(Math.max(...restored.vertices.map(p => p.point[0]))).toBeCloseTo(25.4, 12)
  expect(restoreDimensions(restored)).toEqual([8, 12, 6, 1])
  expect(model).toEqual(original)
})

function restoreDimensions(m: ReturnType<typeof box>) {
  return [m.vertices.length, m.edges.length, m.faces.length, m.bodies.length]
}

function scene(units: DocumentLengthUnit) {
  const brep = box()
  const source = { id: 'a', name: "A #10 'LENGTH_MEASURE(7)'", brep, mesh: tessellateNurbsBrep(brep, 2) }
  return createSolidInstance({ version: 1, sketches: [], units, bodies: [source] }, source.id, 'copy', [
    [1, 0, 0, 76.2],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ])
}

it.each(['cm', 'm', 'in'] as const)(
  'preserves placement and real dimensions on shared and detached %s assemblies',
  async unit => {
    const shared = scene(unit)
    for (const doc of [shared, detachSolidInstances(shared, ['copy'])]) {
      const text = await exportSolidStepAssembly(doc)
      expect(text).toContain(marker[unit])
      expect(text).toContain("''LENGTH_MEASURE(7)''")
      expect(text.match(/=MANIFOLD_SOLID_BREP\(/g)).toHaveLength(doc === shared ? 1 : 2)
      const recovered = importDirectStepV9(text).model
      expect(recovered.bodies).toHaveLength(2)
      expect(Math.max(...recovered.vertices.map(p => p.point[0]))).toBeCloseTo(101.6, 10)
    }
  },
)

it.each(['cm', 'm', 'in'] as const)('checks the original gap in millimetres before exporting %s', unit => {
  const part = box()
  part.vertices[0]!.point[0] += part.toleranceMm * 5
  expect(() => exportDirectStepV9(part)).toThrow()
  expect(() => exportDirectStepV9(part, unit)).toThrow()
})
