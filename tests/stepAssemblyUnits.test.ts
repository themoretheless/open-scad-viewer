import 'fake-indexeddb/auto'
import { beforeAll, describe, expect, it } from 'vitest'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { DOCUMENT_LENGTH_UNITS } from '../src/app/documentUnits'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { applySolidSceneEdit, type SolidSceneEditOptions } from '../src/kernel/solidSceneEdit'
import { exportSolidStepAssembly } from '../src/kernel/solidStepAssembly'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'

const edit = (options: Partial<SolidSceneEditOptions>): SolidSceneEditOptions => ({
  operation: 'transform',
  id: '',
  ids: [],
  createdId: '',
  x: 0,
  y: 0,
  z: 0,
  axis: 'z',
  angle: 0,
  scale: 1,
  ...options,
})
/** Distinct mesh corners of the whole scene; the importer may return the assembly as one body. */
const corners = (document: DirectDocument) =>
  [
    ...new Set(
      document.bodies.flatMap(({ mesh }) =>
        Array.from({ length: mesh.positions.length / 3 }, (_, i) =>
          [0, 1, 2].map(k => (Math.round(mesh.positions[i * 3 + k]! * 1e5) / 1e5 + 0).toFixed(5)).join(' '),
        ),
      ),
    ),
  ].sort()

const isBoxCorner = (corner: string, document: DirectDocument) => {
  const point = corner.split(' ').map(Number)
  return document.bodies.some(({ mesh }) =>
    point.every((value, axis) => {
      const values = Array.from(mesh.positions).filter((_, i) => i % 3 === axis)
      return Math.abs(value - Math.min(...values)) < 1e-4 || Math.abs(value - Math.max(...values)) < 1e-4
    }),
  )
}

describe('STEP assembly placements in document units', () => {
  beforeAll(() => warmGeometryKernel())
  it.each(DOCUMENT_LENGTH_UNITS)('keeps a turned and moved linked copy in place through %s', async units => {
    const brep = createBrepBox([0, 0, 0], [25.4, 10, 5])
    const mesh = tessellateNurbsBrep(brep, 2)
    let document: DirectDocument = {
      ...emptyDirectDocument(),
      units,
      bodies: [{ id: 'part', name: 'part', brep, mesh: { positions: mesh.positions, indices: mesh.indices } }],
    }
    document = applySolidSceneEdit(
      document,
      edit({ operation: 'instance-create', id: 'part', createdId: 'copy', x: 63.5, y: 12.7, z: 1.5 }),
    )
    document = applySolidSceneEdit(
      document,
      edit({ operation: 'instance-transform', id: 'copy', ids: ['copy'], x: 3, angle: 90 }),
    )
    const expected = corners(document)
    expect(expected.length).toBeGreaterThanOrEqual(16)
    const text = await exportSolidStepAssembly(document)
    const { document: restored } = await prepareSolidStepImport(text, emptyDirectDocument())
    const all = corners(restored)
    // Display subdivision may differ, so compare the box corners: each must come back in place.
    for (const corner of expected) if (isBoxCorner(corner, document)) expect(all).toContain(corner)
  })
})
