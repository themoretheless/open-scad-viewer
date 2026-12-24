import { beforeAll, it, expect } from 'vitest'
import { numericRectangle, numericSlotSources } from '../src/app/numericSketchAuthoring'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { prepareSolidProfile } from '../src/kernel/solidProfilePreparation'
import { offsetSketch, transformSketch, xyPlane } from '../src/app/directSketchGeometry'
import type { DirectSketch } from '../src/app/directModeling'
import { combineSketchProfiles } from '../src/app/retainedSketchProfile'
import { slotDimensions, slotMatchesSketch } from '../src/app/sketchPrimitives'
beforeAll(warmGeometryKernel)
it('bounds rectangle corners, dimensions and non-finite input', () => {
  expect(numericRectangle([20, -5], [10, 6])).toEqual([
    [20, -5],
    [30, -5],
    [30, 1],
    [20, 1],
  ])
  for (const [point, size] of [
    [
      [0, 0],
      [0, 10],
    ],
    [
      [0, 0],
      [NaN, 10],
    ],
    [
      [999999, 0],
      [2, 1],
    ],
    [
      [0, 0],
      [1e6 + 1, 10],
    ],
  ])
    expect(numericRectangle(point as [number, number], size as [number, number])).toBeNull()
})
it.each([
  [0, 0, 10, 0],
  [10, 0, 0, 0],
  [0, 0, 3, 4],
  [3, 4, 0, 0],
])('retains slot lines and rational end caps for centers %s,%s,%s,%s', (x0, y0, x1, y1) => {
  const input = numericSlotSources([x0, y0], [x1, y1], 4, xyPlane())!
  const { report, document } = prepareSolidProfile(input.document, input.ids, 1e-7)
  expect(report.accepted, report.detail).toBe(true)
  expect(document.sketches).toHaveLength(1)
  const profile = document.sketches[0].retainedProfile!
  expect(profile.loops[0].filter(c => c.degree === 1)).toHaveLength(2)
  expect(profile.loops[0].filter(c => c.degree === 2)).toHaveLength(4)
  expect(profile.areaMm2).toBeCloseTo(Math.hypot(x1 - x0, y1 - y0) * 4 + 4 * Math.PI, 9)
  expect(profile.loops[0].some(c => c.weights?.some(w => w !== 1))).toBe(true)
})
it('refuses coincident centers, bad width and contours beyond the coordinate limit', () => {
  for (const [a, b, width] of [
    [[0, 0], [0, 0], 4],
    [[0, 0], [1e-7, 0], 4],
    [[0, 0], [10, 0], 0.01],
    [[0, 0], [10, 0], Infinity],
    [[999999, 0], [999990, 0], 4],
  ])
    expect(numericSlotSources(a as [number, number], b as [number, number], width as number, xyPlane())).toBeNull()
})
it('keeps the dimensions of a slot through moves, turns, scaling and offsets', () => {
  const slot = { a: [1, 2] as [number, number], b: [13, 7] as [number, number], width: 4 }
  const input = numericSlotSources(slot.a, slot.b, slot.width, xyPlane())!
  const built = prepareSolidProfile(input.document, input.ids, 1e-7)
  const { retainedProfile, points } = built.document.sketches[0]!
  const sketch = { id: 's', name: 'Slot', closed: true, points, retainedProfile: retainedProfile!, slot }
  const holds = (next: DirectSketch, width: number, distance = 13) => {
    expect(slotMatchesSketch(next.slot!, next.points)).toBe(true)
    expect(next.slot!.width).toBeCloseTo(width, 9)
    expect(slotDimensions(next.slot!)!.centerDistance).toBeCloseTo(distance, 9)
  }
  holds(transformSketch(sketch, [30, -8], 0, 1), 4)
  holds(transformSketch(sketch, [0, 0], 37, 1), 4)
  holds(transformSketch(sketch, [5, 5], 90, 1, [100, 0]), 4)
  holds(transformSketch(sketch, [0, 0], -20, 1.5), 6, 19.5)
  holds(offsetSketch(sketch, 1), 6)
  holds(offsetSketch(sketch, -0.5), 3)
  // The outline turns about the same point as without stored dimensions.
  const plain: DirectSketch = { ...sketch }
  delete plain.slot
  const [kept, bare] = [sketch, plain].map(s => transformSketch(s, [0, 0], 37, 1).points)
  kept!.forEach((p, i) => expect(Math.hypot(p[0] - bare![i]![0], p[1] - bare![i]![1])).toBeLessThan(1e-9))
  // A slot joined with another profile is no longer one.
  const beside = { ...plain, ...transformSketch(plain, [3, 9], 0, 1), id: 't' }
  expect(combineSketchProfiles([sketch, beside], 'union').slot).toBeUndefined()
  expect(sketch.slot).toEqual(slot)
})
