import { describe, expect, it } from 'vitest'
import { runoutDefaults } from '../src/app/runoutDefaults'

/** A 4 × 10 mm sheet in z = 0; its v direction runs along y. */
const sheet = {
  degreeU: 1,
  degreeV: 1,
  knotsU: [0, 0, 1, 1],
  knotsV: [0, 0, 1, 1],
  controlPoints: [
    [
      [0, 0, 0],
      [0, 10, 0],
    ],
    [
      [4, 0, 0],
      [4, 10, 0],
    ],
  ],
  weights: [
    [1, 1],
    [1, 1],
  ],
}
const line = (a: number[], b: number[]) => ({ degree: 1, knots: [0, 0, 1, 1], controlPoints: [a, b], weights: [1, 1] })

describe('starting values of the G2 runout', () => {
  it('puts the seam as far from the edge as the target curve rises above it', () => {
    expect(runoutDefaults(sheet, 'vMax', line([0, 10, 2], [4, 10, 2]))).toEqual({ position: 80, tangentLengthMm: 2 })
    expect(runoutDefaults(sheet, 'vMin', line([0, 0, 2], [4, 0, 2]))).toEqual({ position: 20, tangentLengthMm: 2 })
    expect(runoutDefaults(sheet, 'uMax', line([4, 0, 1], [4, 10, 1]))).toEqual({ position: 75, tangentLengthMm: 1 })
  })
  it('keeps the seam inside the source for a far curve and proposes nothing for a curve on the edge', () => {
    expect(runoutDefaults(sheet, 'vMax', line([0, 10, 50], [4, 10, 50]))).toEqual({ position: 10, tangentLengthMm: 9 })
    expect(runoutDefaults(sheet, 'vMax', line([0, 10, 0], [4, 10, 0]))).toBeNull()
  })
})
