import { describe, expect, it } from 'vitest'
import {
  alignedPlacement,
  polylineArcLength,
  rotationAboutPoint,
  samplePolylinePlacements,
  type Vec3,
} from '../src/kernel/pathPlacementMath'

function assertOrthogonalRotation(m: number[][]) {
  expect(m[3]).toEqual([0, 0, 0, 1])
  for (let i = 0; i < 3; i++) {
    for (let j = 0; j < 3; j++) {
      const dot = m[0]![i]! * m[0]![j]! + m[1]![i]! * m[1]![j]! + m[2]![i]! * m[2]![j]!
      expect(dot).toBeCloseTo(i === j ? 1 : 0, 12)
    }
  }
  const det =
    m[0]![0]! * (m[1]![1]! * m[2]![2]! - m[1]![2]! * m[2]![1]!) -
    m[0]![1]! * (m[1]![0]! * m[2]![2]! - m[1]![2]! * m[2]![0]!) +
    m[0]![2]! * (m[1]![0]! * m[2]![1]! - m[1]![1]! * m[2]![0]!)
  expect(det).toBeCloseTo(1, 12)
}

function applyVec(m: number[][], v: Vec3): Vec3 {
  return [
    m[0]![0]! * v[0] + m[0]![1]! * v[1] + m[0]![2]! * v[2],
    m[1]![0]! * v[0] + m[1]![1]! * v[1] + m[1]![2]! * v[2],
    m[2]![0]! * v[0] + m[2]![1]! * v[1] + m[2]![2]! * v[2],
  ]
}

describe('pathPlacementMath invariants', () => {
  it('produces proper orthogonal 4x4 rotations for arbitrary axes and angles', () => {
    const raw: Vec3 = [1, 2, -3]
    const n = Math.hypot(...raw)
    const axis: Vec3 = [raw[0] / n, raw[1] / n, raw[2] / n]
    for (const angle of [0, 0.37, Math.PI / 2, Math.PI, -2.1]) {
      const m = rotationAboutPoint(axis, angle, [5, -2, 7], [3, 1, -4])
      assertOrthogonalRotation(m)
    }
  })

  it('handles exact 180° tangent reversal with determinant +1', () => {
    const m = alignedPlacement([1, 0, 0], [-1, 0, 0], [0, 0, 0], [10, 0, 0])
    assertOrthogonalRotation(m)
    const mapped = applyVec(m, [1, 0, 0])
    expect(mapped[0]).toBeCloseTo(-1, 12)
    expect(mapped[1]).toBeCloseTo(0, 12)
    expect(mapped[2]).toBeCloseTo(0, 12)
    expect([m[0]![3], m[1]![3], m[2]![3]]).toEqual([10, 0, 0])
  })

  it('skips zero-length consecutive segments without NaN tangents', () => {
    const pts: Vec3[] = [
      [0, 0, 0],
      [0, 0, 0],
      [10, 0, 0],
      [10, 0, 0],
      [10, 10, 0],
    ]
    expect(polylineArcLength(pts, false)).toBeCloseTo(20, 12)
    const placements = samplePolylinePlacements(pts, 5, { align: true })
    expect(placements).toHaveLength(4)
    for (const { matrix } of placements) {
      assertOrthogonalRotation(matrix)
      for (const row of matrix) for (const val of row) expect(Number.isFinite(val)).toBe(true)
    }
    expect(placements[1]!.matrix[0]![3]).toBeCloseTo(10, 9)
    expect(placements[1]!.matrix[1]![3]).toBeCloseTo(0, 9)
    expect(placements[3]!.matrix[0]![3]).toBeCloseTo(10, 9)
    expect(placements[3]!.matrix[1]![3]).toBeCloseTo(10, 9)
  })

  it('handles count=2 on open and closed polylines and preserves indices with omitted set', () => {
    const pts: Vec3[] = [
      [0, 0, 0],
      [10, 0, 0],
      [10, 10, 0],
      [0, 10, 0],
    ]
    const open2 = samplePolylinePlacements(pts, 2, { closed: false })
    expect(open2).toHaveLength(1)
    expect(open2[0]!.index).toBe(1)
    expect(open2[0]!.matrix[0]![3]).toBeCloseTo(0, 9)
    expect(open2[0]!.matrix[1]![3]).toBeCloseTo(10, 9)

    const closed2 = samplePolylinePlacements(pts, 2, { closed: true })
    expect(closed2).toHaveLength(1)
    expect(closed2[0]!.index).toBe(1)
    expect(closed2[0]!.matrix[0]![3]).toBeCloseTo(10, 9)
    expect(closed2[0]!.matrix[1]![3]).toBeCloseTo(10, 9)

    const skipped = samplePolylinePlacements(pts, 4, { closed: true, omitted: new Set([2]) })
    expect(skipped.map(s => s.index)).toEqual([1, 3])
    expect(skipped[1]!.matrix[0]![3]).toBeCloseTo(0, 9)
    expect(skipped[1]!.matrix[1]![3]).toBeCloseTo(10, 9)
  })
})
