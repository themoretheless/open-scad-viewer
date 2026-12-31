import { beforeAll, expect, it } from 'vitest'
import type { DirectDocument } from '../src/app/directModeling'
import {
  SURFACE_BANDS,
  surfaceBand,
  surfaceMapFaces,
  surfaceMapPoint,
  surfaceQuantity,
  surfaceRange,
} from '../src/app/surfaceMap'
import { booleanNurbsBrep, createBrepBox, createBrepCylinder, type NurbsBrep } from '../src/kernel/geometry/brep'
import { revolveBrepProfile } from '../src/kernel/geometry/brep/core'
import { probeSurface, surfaceMap } from '../src/kernel/geometry/brep/surfaceValues'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { applySolidBrepTool } from '../src/kernel/solidBrepTool'

beforeAll(async () => {
  await warmGeometryKernel()
}, 120_000)

const up: [number, number, number] = [0, 0, 1]
const cone = () =>
  revolveBrepProfile([
    [0, 0],
    [5, 0],
    [2, 6],
    [0, 6],
  ])
/** The first wall that is neither flat nor level. */
const curved = (model: NurbsBrep) =>
  model.faces.findIndex(({ surface }) => {
    const heights = surface.controlPoints.flat().map(point => point[2]!)
    return surface.degreeU + surface.degreeV > 2 && Math.max(...heights) - Math.min(...heights) > 1
  })

it('reads the same number whatever the display mesh is', () => {
  const model = cone()
  const lean = (Math.atan(0.5) * 180) / Math.PI
  for (const segments of [2, 9, 24]) {
    const map = surfaceMap(model, up, segments)
    const walls = map.faces.flatMap((face, i) => (face === curved(model) ? map.indices.slice(i * 3, i * 3 + 3) : []))
    expect(walls.length).toBeGreaterThan(0)
    for (const slot of walls) {
      const radius = Math.hypot(map.positions[slot * 3]!, map.positions[slot * 3 + 1]!)
      expect(map.slopesDeg[slot]).toBeCloseTo(lean, 6)
      expect(map.high[slot]).toBeCloseTo(Math.cos(Math.atan(0.5)) / radius, 6)
      expect(map.low[slot]).toBeCloseTo(0, 6)
    }
  }
  // The point of a flat triangle lies inside the cone; the number belongs to its foot.
  const at = probeSurface(model, curved(model), [2.4, 2.4, 3], up)
  expect(at.slopeDeg).toBeCloseTo(lean, 6)
  expect(Math.hypot(at.point[0], at.point[1])).toBeCloseTo(5 - at.point[2] / 2, 6)
}, 120_000)

it('tells a bore from a boss and a ceiling from a floor', () => {
  const block = createBrepBox([-10, -10, 0], [10, 10, 8])
  const part = booleanNurbsBrep(block, createBrepCylinder(4, 8), 'difference')
  const map = surfaceMap(part, up, 6)
  const all = map.low.map((low, i) => ({ low, high: map.high[i]!, slopeDeg: map.slopesDeg[i]! }))
  const bends = all.map(at => surfaceQuantity(at, 'curvature')!)
  expect(Math.min(...bends)).toBeCloseTo(-0.25, 6)
  expect(Math.max(...bends)).toBeCloseTo(0, 6)
  expect(new Set(all.map(at => Math.round(at.slopeDeg!)))).toEqual(new Set([-90, 0, 90]))
  expect(surfaceRange(map, 'curvature')[0]).toBeCloseTo(-0.25, 6)
  // Turned over, floors become ceilings.
  const turned = surfaceMap(part, [0, 0, -3], 6)
  turned.slopesDeg.forEach((slope, i) => expect(slope).toBeCloseTo(-map.slopesDeg[i]!, 6))
}, 120_000)

it('colours every triangle and finds the point under the cursor', () => {
  const map = surfaceMap(cone(), up, 4)
  const faces = surfaceMapFaces(map, 'slope', [-90, 90])
  expect(faces.length).toBeGreaterThan(8)
  expect(new Set(faces.map(face => face.style)).size).toBe(3)
  expect(surfaceBand(-90, [-90, 90])).toBe(0)
  expect(surfaceBand(90, [-90, 90])).toBe(SURFACE_BANDS - 1)
  expect(surfaceBand(500, [-90, 90])).toBe(SURFACE_BANDS - 1)
  expect(surfaceBand(null, [-90, 90])).toBeNull()
  const slots = map.indices.slice(0, 3)
  const middle = [0, 1, 2].map(k => slots.reduce((sum, slot) => sum + map.positions[slot * 3 + k]! / 3, 0))
  const found = surfaceMapPoint(map, 0, middle, p => [p[0]! + 0.1 * p[2]!, p[1]! + 0.2 * p[2]!])
  // The projection is linear, so the middle on the screen is the middle in space.
  const seen = surfaceMapPoint(map, 0, [middle[0]! + 0.1 * middle[2]!, middle[1]! + 0.2 * middle[2]!], p => [
    p[0]! + 0.1 * p[2]!,
    p[1]! + 0.2 * p[2]!,
  ])
  expect(found).toHaveLength(3)
  seen.forEach((x, k) => expect(x).toBeCloseTo(middle[k]!, 9))
}, 120_000)

it('hands the map and one place of it to the editor', () => {
  const brep = cone()
  const document = {
    version: 1,
    sketches: [],
    bodies: [{ id: 'cone', name: 'Cone', brep, mesh: { positions: [], indices: [] } }],
  } as unknown as DirectDocument
  const asked = [
    { kind: 'surfaceMap', id: 'cone', direction: up, segments: 3 },
    { kind: 'surfaceProbe', id: 'cone', face: curved(brep), near: [5, 0, 0], direction: up },
  ] as const
  for (const options of asked) {
    const result = applySolidBrepTool(document, { ...options } as Parameters<typeof applySolidBrepTool>[1])
    const expected = mainSolidExpectation({
      kind: 'brepTool',
      document,
      options: { ...options } as Parameters<typeof applySolidBrepTool>[1],
    })
    expect(mainSolidResult(expected, result)).toBe(true)
  }
  expect(() => applySolidBrepTool(document, { ...asked[0], direction: [...up], segments: 99 })).toThrow('detail')
}, 120_000)
