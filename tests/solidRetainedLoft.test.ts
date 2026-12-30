import { expect, it } from 'vitest'
import { createRuledSketchLoft, analyzeNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { exportDirectStepV3, importDirectStepV3 } from '../src/kernel/cadNurbsStep'
import { ellipseSketch } from '../src/app/retainedSketchProfile'
import type { DirectSketch } from '../src/app/directModeling'
import { retainedLoftFixture } from './support/retainedLoftFixture'
it('preserves rational contours and holes in a scaled translated ruled loft with the expected volume', async () => {
  const sketches = await retainedLoftFixture(),
    before = structuredClone(sketches)
  const result = createRuledSketchLoft(sketches, ['base', 'top'])
  expect(result.brep.bodies).toHaveLength(1)
  expect(result.brep.faces.filter(face => face.holes.length === 1)).toHaveLength(2)
  expect(result.brep.faces.some(face => face.surface.weights.flat().some(w => w !== 1))).toBe(true)
  expect(analyzeNurbsBrep(result.brep).signedVolumeMm3).toBeCloseTo((560 * Math.PI) / 3, 6)
  expect(sketches).toEqual(before)
})
it('places loft sections in a common tilted basis including tangential plane displacement', async () => {
  const sketches = await retainedLoftFixture()
  sketches[0].plane = { origin: [11, 13, 17], u: [0, 1, 0], v: [0, 0, 1] }
  sketches[1].plane = { origin: [21, 15, 20], u: [0, 1, 0], v: [0, 0, 1] }
  const result = createRuledSketchLoft(sketches, ['base', 'top'])
  expect(result.brep.vertices.some(vertex => vertex.point.every((v, i) => Math.abs(v - [21, 26, 27][i]) < 1e-10))).toBe(
    true,
  )
  expect(analyzeNurbsBrep(result.brep).signedVolumeMm3).toBeCloseTo((560 * Math.PI) / 3, 6)
})
it('joins sections of different shape from either end and keeps them through STEP', async () => {
  await warmGeometryKernel()
  const plane = { origin: [0, 0, 10], u: [1, 0, 0], v: [0, 1, 0] } as const
  const sketches: DirectSketch[] = [
    {
      id: 'square',
      name: 'Square',
      closed: true,
      points: [
        [-5, -5],
        [5, -5],
        [5, 5],
        [-5, 5],
      ],
    },
    { id: 'circle', name: 'Circle', closed: true, points: [], analytic: { kind: 'circle', center: [1, 0], radius: 4 } },
    {
      ...ellipseSketch({ center: [0, 0], radiusA: 6, radiusB: 3, rotation: 30 }),
      id: 'ellipse',
      name: 'Ellipse',
      closed: true,
    },
  ]
  sketches[1]!.plane = structuredClone(plane) as unknown as DirectSketch['plane']
  sketches[2]!.plane = { ...structuredClone(plane), origin: [0, 0, 18] } as unknown as DirectSketch['plane']
  const before = structuredClone(sketches)
  const up = analyzeNurbsBrep(createRuledSketchLoft(sketches, ['square', 'circle']).brep).signedVolumeMm3
  const down = analyzeNurbsBrep(createRuledSketchLoft(sketches, ['circle', 'square']).brep).signedVolumeMm3
  expect(up).toBeGreaterThan(160 * Math.PI)
  expect(up).toBeLessThan(1000)
  expect(down).toBeCloseTo(up, 5)
  const three = createRuledSketchLoft(sketches, ['square', 'circle', 'ellipse']).brep
  const whole = analyzeNurbsBrep(three).signedVolumeMm3
  const back = importDirectStepV3(exportDirectStepV3(three).text).model
  expect(back.faces).toHaveLength(three.faces.length)
  expect(analyzeNurbsBrep(back).signedVolumeMm3).toBeCloseTo(whole, 5)
  expect(sketches).toEqual(before)
})
it('joins brackets that no point sees whole and keeps them through STEP', async () => {
  await warmGeometryKernel()
  const bracket = (id: string, reach: number, wall: number, z: number): DirectSketch => ({
    id,
    name: id,
    closed: true,
    points: [
      [0, 0],
      [reach, 0],
      [reach, wall],
      [wall, wall],
      [wall, 10 - wall],
      [reach, 10 - wall],
      [reach, 10],
      [0, 10],
    ],
    plane: { origin: [0, 0, z], u: [1, 0, 0], v: [0, 1, 0] },
  })
  const { brep } = createRuledSketchLoft([bracket('low', 10, 2, 0), bracket('high', 14, 1, 12)], ['low', 'high'])
  // The area is the outer rectangle minus the opening, quadratic in height: integrated exactly by Simpson's rule.
  const area = (reach: number, wall: number) => 10 * reach - (reach - wall) * (10 - 2 * wall)
  const volume = (12 / 6) * (area(10, 2) + 4 * area(12, 1.5) + area(14, 1))
  expect(analyzeNurbsBrep(brep).signedVolumeMm3).toBeCloseTo(volume, 6)
  const back = importDirectStepV3(exportDirectStepV3(brep).text).model
  expect(back.faces).toHaveLength(10)
  expect(analyzeNurbsBrep(back).signedVolumeMm3).toBeCloseTo(volume, 6)
})
it('refuses sections that no rulings join without changing them', async () => {
  const sketches = await retainedLoftFixture(),
    before = structuredClone(sketches)
  // Another hole than below.
  const solid = structuredClone(sketches)
  solid[1]!.retainedProfile!.loops.splice(1)
  expect(() => createRuledSketchLoft(solid, ['base', 'top'])).toThrow(/no hole to lead to/)
  const tilted = structuredClone(sketches)
  tilted[1]!.plane!.u = [0, 0, 1]
  expect(() => createRuledSketchLoft(tilted, ['base', 'top'])).toThrow(/one side of the next section's plane/)
  expect(() => createRuledSketchLoft(sketches, ['base', 'top', 'base'])).toThrow(/one side of the next section's plane/)
  expect(sketches).toEqual(before)
})
it('joins sections in tilted planes and keeps them through STEP', async () => {
  await warmGeometryKernel()
  // A cylinder cut aslant: the rulings of the loft are its own.
  const [cos, sin] = [Math.cos(0.5), Math.sin(0.5)]
  const sketches: DirectSketch[] = [
    { id: 'round', name: 'Round', closed: true, points: [], analytic: { kind: 'circle', center: [0, 0], radius: 3 } },
    {
      ...ellipseSketch({ center: [0, 0], radiusA: 3 / cos, radiusB: 3, rotation: 0 }),
      id: 'slant',
      name: 'Slant',
      closed: true,
      plane: { origin: [0, 0, 10], u: [cos, 0, -sin], v: [0, 1, 0] },
    },
  ]
  const before = structuredClone(sketches)
  for (const ids of [
    ['round', 'slant'],
    ['slant', 'round'],
  ]) {
    const { brep } = createRuledSketchLoft(sketches, ids)
    expect(analyzeNurbsBrep(brep).signedVolumeMm3).toBeCloseTo(90 * Math.PI, 5)
    const back = importDirectStepV3(exportDirectStepV3(brep).text).model
    expect(back.faces).toHaveLength(brep.faces.length)
    expect(analyzeNurbsBrep(back).signedVolumeMm3).toBeCloseTo(90 * Math.PI, 5)
  }
  expect(sketches).toEqual(before)
})
it('leads one outline to two sketches of the next plane and keeps the fork through STEP', async () => {
  await warmGeometryKernel()
  const above = { origin: [0, 0, 20], u: [1, 0, 0], v: [0, 1, 0] }
  // The second circle is drawn in the same plane from another origin.
  const aside = { origin: [12, 0, 20], u: [0, 1, 0], v: [-1, 0, 0] }
  const round = (id: string, center: [number, number], radius: number, plane?: unknown) =>
    ({ id, name: id, closed: true, points: [], analytic: { kind: 'circle', center, radius }, plane }) as DirectSketch
  const sketches = [round('base', [0, 0], 10), round('left', [-12, 0], 4, above), round('right', [0, 0], 4, aside)]
  const before = structuredClone(sketches)
  const { brep, mesh } = createRuledSketchLoft(sketches, ['base', 'left', 'right'])
  expect(brep.bodies).toHaveLength(1)
  const volume = analyzeNurbsBrep(brep).signedVolumeMm3
  expect(volume).toBeCloseTo(5145.186, 2)
  expect(mesh.indices.length).toBeGreaterThan(0)
  const down = createRuledSketchLoft(sketches, ['left', 'right', 'base']).brep
  expect(analyzeNurbsBrep(down).signedVolumeMm3).toBeCloseTo(volume, 3)
  const back = importDirectStepV3(exportDirectStepV3(brep).text).model
  expect(back.faces).toHaveLength(brep.faces.length)
  expect(analyzeNurbsBrep(back).signedVolumeMm3).toBeCloseTo(volume, 4)
  expect(() => createRuledSketchLoft(sketches, ['left', 'right'])).toThrow(/two or more planes/)
  expect(sketches).toEqual(before)
})
