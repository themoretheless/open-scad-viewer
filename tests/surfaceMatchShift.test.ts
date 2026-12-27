import { expect, it } from 'vitest'
import { surfaceMatchShift } from '../src/kernel/surfaceMatchShift'
import { evaluateNurbsSurface, type NurbsSurface } from '../src/kernel/nurbsSurface'

const surface = (): NurbsSurface => ({
  degreeU: 3,
  degreeV: 2,
  knotsU: [0, 0, 0, 0, 1, 1, 1, 1],
  knotsV: [0, 0, 0, 1, 2, 3, 3, 3],
  controlPoints: Array.from({ length: 4 }, (_, i) =>
    Array.from({ length: 5 }, (_, j) => [i * 4, j * 3, Math.sin(i + j)]),
  ),
  weights: Array.from({ length: 4 }, (_, i) => Array.from({ length: 5 }, (_, j) => 1 + 0.05 * i * j)),
  periodicU: false,
  periodicV: false,
})

it('bounds the shift of every seam span and tells whether the far edge stayed', () => {
  const before = surface()
  const after = surface()
  // Two rows at the seam move, only near the start of it, and one weight changes.
  after.controlPoints[0]![0]![2]! += 0.4
  after.controlPoints[1]![1]![0]! -= 0.3
  after.weights[1]![0]! *= 1.2
  const { spans, oppositeEdgeKept } = surfaceMatchShift(before, after, 'uMin')
  expect(oppositeEdgeKept).toBe(true)
  expect(spans.map(s => [s.from, s.to])).toEqual([
    [0, 1],
    [1, 2],
    [2, 3],
  ])
  expect(spans[2]!.upperMm).toBe(0)
  for (const { from, to, upperMm } of spans) {
    let measured = 0
    for (let i = 0; i <= 24; i++)
      for (let j = 0; j <= 24; j++) {
        const [u, v] = [i / 24, from + ((to - from) * j) / 24]
        const [p, q] = [before, after].map(s => evaluateNurbsSurface(s, u, v).point)
        measured = Math.max(measured, Math.hypot(...p!.map((x, k) => x - q![k]!)))
      }
    expect(measured).toBeLessThanOrEqual(upperMm + 1e-12)
  }
  expect(spans[1]!.upperMm).toBeCloseTo(0.3)
})

it('reports a far edge that moved with a surface of too few rows', () => {
  const before = surface()
  const after = surface()
  after.controlPoints[2]![4]![1]! += 0.1
  expect(surfaceMatchShift(before, after, 'vMin').oppositeEdgeKept).toBe(false)
  expect(surfaceMatchShift(before, after, 'vMax').oppositeEdgeKept).toBe(true)
})
