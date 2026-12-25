import { describe, expect, it } from 'vitest'
import { cylindricalDiameter, diameterOffsetMm } from '../src/features/directModeler/diameterEdit'

const unit = [
  [1, 0],
  [1, 1],
  [0, 1],
  [-1, 1],
  [-1, 0],
  [-1, -1],
  [0, -1],
  [1, -1],
  [1, 0],
] as const

function cylinder(radius: number, height: number) {
  return {
    degreeU: 2,
    degreeV: 1,
    knotsU: [0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4],
    knotsV: [0, 0, 1, 1],
    controlPoints: unit.map(([x, y]) => [
      [radius * x, radius * y, 0],
      [radius * x, radius * y, height],
    ]),
    weights: unit.map((_, index) => {
      const weight = index % 2 === 0 ? 1 : Math.SQRT1_2
      return [weight, weight]
    }),
  }
}

describe('cylindricalDiameter', () => {
  it('reads the diameter of the analytic four-quadrant cylinder net', () => {
    expect(cylindricalDiameter(cylinder(4, 12))).toBeCloseTo(8, 12)
  })

  it('reads quarter-patch cylinders used by the stock builders', () => {
    const quarter = (angle: number) => {
      const c = Math.cos(angle),
        s = Math.sin(angle)
      const radius = 6
      // segment start P0, shoulder P1 and end P2 of a 90° arc
      const r0 = [radius * c, radius * s, 0]
      const r2 = [-radius * s, radius * c, 0]
      const r1 = [r0[0]! + r2[0]!, r0[1]! + r2[1]!, 0]
      const shift = (p: number[]) => [p[0]!, p[1]!, 12]
      return [
        [r0, shift(r0)],
        [r1, shift(r1)],
        [r2, shift(r2)],
      ]
    }
    const patch = {
      degreeU: 2,
      degreeV: 1,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 1, 1],
      controlPoints: quarter(Math.PI / 2),
      weights: [
        [1, 1],
        [Math.SQRT1_2, Math.SQRT1_2],
        [1, 1],
      ],
    }
    expect(cylindricalDiameter(patch)).toBeCloseTo(12, 10)
    const transposed = {
      ...patch,
      degreeU: 1,
      degreeV: 2,
      knotsU: patch.knotsV,
      knotsV: patch.knotsU,
      controlPoints: patch.controlPoints[0]!.map((_, col) => patch.controlPoints.map(row => row[col]!)),
      weights: patch.weights[0]!.map((_, col) => patch.weights.map(row => row[col]!)),
    }
    expect(cylindricalDiameter(transposed)).toBeCloseTo(12, 10)
  })

  it('accepts transposed and reversed nets with the same cylinder', () => {
    const base = cylinder(4, 12)
    const transposed = {
      ...base,
      degreeU: 1,
      degreeV: 2,
      knotsU: base.knotsV,
      knotsV: base.knotsU,
      controlPoints: base.controlPoints[0]!.map((_, column) => base.controlPoints.map(row => row[column]!)),
      weights: base.weights[0]!.map((_, column) => base.weights.map(row => row[column]!)),
    }
    expect(cylindricalDiameter(transposed)).toBeCloseTo(8, 12)
    const reversed = { ...base, controlPoints: [...base.controlPoints].reverse() }
    expect(cylindricalDiameter(reversed)).toBeCloseTo(8, 12)
  })

  it('refuses planes, cones and other non-cylindrical nets', () => {
    expect(
      cylindricalDiameter({
        degreeU: 1,
        degreeV: 1,
        knotsU: [0, 0, 1, 1],
        knotsV: [0, 0, 1, 1],
        controlPoints: [
          [
            [0, 0, 0],
            [1, 0, 0],
          ],
          [
            [0, 1, 0],
            [1, 1, 0],
          ],
        ],
        weights: [
          [1, 1],
          [1, 1],
        ],
      }),
    ).toBeUndefined()
    const cone = cylinder(4, 12)
    cone.controlPoints = cone.controlPoints.map(row => [row[0]!, [row[1]![0]! * 0.5, row[1]![1]! * 0.5, 12]])
    expect(cylindricalDiameter(cone)).toBeUndefined()
    const sphereLike = cylinder(4, 12)
    sphereLike.controlPoints = sphereLike.controlPoints.map((row, index) => [
      row[0]!,
      [row[1]![0]! + (index % 2), row[1]![1]!, row[1]![2]!],
    ])
    expect(cylindricalDiameter(sphereLike)).toBeUndefined()
    // A 45° rational arc has equal control legs but chord/leg = 2·cos(22.5°),
    // not √2; it must not be reported as a cylindrical quarter patch.
    const half = Math.PI / 4
    const r0 = [6, 0, 0]
    const r2 = [6 * Math.cos(half), 6 * Math.sin(half), 0]
    const tangent = (p: number[], angle: number) => [p[0]! - Math.sin(angle), p[1]! + Math.cos(angle), 0]
    const t0 = tangent(r0, 0)
    const t2 = tangent(r2, half)
    // Intersection of the two tangents for a symmetric 45° arc.
    const shoulder = [r0[0]! + t0[0]! * Math.tan(half / 2), r0[1]! + t0[1]! * Math.tan(half / 2), 0]
    void t2
    const eighthArc = {
      degreeU: 2,
      degreeV: 1,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 1, 1],
      controlPoints: [
        [r0, [r0[0]!, r0[1]!, 12]],
        [shoulder, [shoulder[0]!, shoulder[1]!, 12]],
        [r2, [r2[0]!, r2[1]!, 12]],
      ],
      weights: [
        [1, 1],
        [Math.cos(half / 2), Math.cos(half / 2)],
        [1, 1],
      ],
    }
    expect(cylindricalDiameter(eighthArc)).toBeUndefined()
    const wrongWeights = cylinder(4, 12)
    wrongWeights.weights = unit.map(() => [1, 1])
    expect(cylindricalDiameter(wrongWeights)).toBeUndefined()
  })

  it('converts a diameter edit into a signed radial offset', () => {
    expect(diameterOffsetMm(8, 10)).toBe(1)
    expect(diameterOffsetMm(8, 6)).toBe(-1)
    expect(diameterOffsetMm(8, 8)).toBe(0)
  })
})
