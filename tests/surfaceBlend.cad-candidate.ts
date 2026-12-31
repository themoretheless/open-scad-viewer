import { beforeAll, describe, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { evaluateNurbsSurface, type NurbsSurface } from '../src/kernel/nurbsSurface'
import {
  blendGains,
  blendSurfaces,
  facingBoundaries,
  validSurfaceBlend,
  type SurfaceBlendOptions,
} from '../src/kernel/surfaceBlend'

beforeAll(async () => {
  await warmGeometryKernel()
})

/** A flat or arched strip along X, with the given edges across Y. */
const strip = (from: number, to: number, height: number, arch = 0, turned = false): NurbsSurface => {
  const xs = turned ? [20, 10, 0] : [0, 10, 20]
  return {
    degreeU: 2,
    degreeV: 1,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 1, 1],
    controlPoints: xs.map(x => [
      [x, from, height + (x === 10 ? arch : 0)],
      [x, to, height + (x === 10 ? arch : 0)],
    ]),
    weights: xs.map(() => [1, 1]),
  }
}
const options = (a: NurbsSurface, b: NurbsSurface): SurfaceBlendOptions => ({
  a,
  b,
  ...facingBoundaries(a, b),
  tension: [1, 1],
})

describe('a smooth blend between two surfaces', () => {
  it('finds the edges that face each other, also when one runs the other way', () => {
    const a = strip(0, 10, 0)
    expect(facingBoundaries(a, strip(15, 25, 5))).toEqual({ boundaries: ['vMax', 'vMin'], reverse: false })
    expect(facingBoundaries(a, strip(15, 25, 5, 0, true))).toEqual({ boundaries: ['vMax', 'vMin'], reverse: true })
    expect(facingBoundaries(a, strip(-25, -15, 0))).toEqual({ boundaries: ['vMin', 'vMax'], reverse: false })
  })

  it('keeps position, tangent plane and curvature at both edges and leaves the sources alone', () => {
    const [a, b] = [strip(0, 10, 0, 3), strip(16, 30, 8, 1, true)]
    const before = structuredClone([a, b])
    const made = blendSurfaces(options(a, b))
    expect(validSurfaceBlend(made)).toBe(true)
    expect(made.accepted).toBe(true)
    expect(made.quality!.gap).toBeLessThan(1e-9)
    expect(made.quality!.angle).toBeLessThan(1e-6)
    expect(made.quality!.curvature).toBeLessThan(1e-5)
    expect([a, b]).toEqual(before)
    const [patch] = made.patches
    const [start, end] = [0, 1].map(v => evaluateNurbsSurface(patch!, 0.25, v).point)
    const [on, other] = [evaluateNurbsSurface(a, 0.25, 1).point, evaluateNurbsSurface(b, 0.75, 0).point]
    for (let k = 0; k < 3; k++) {
      expect(start![k]).toBeCloseTo(on[k]!, 9)
      expect(end![k]).toBeCloseTo(other[k]!, 9)
    }
  })

  it('says that a blend joined crosswise folds over itself', () => {
    const o = options(strip(0, 10, 0, 3), strip(16, 30, 8, 1))
    const made = blendSurfaces({ ...o, reverse: !o.reverse })
    expect(made.folds).toBe(true)
    expect(made.accepted).toBe(false)
    expect(validSurfaceBlend(made)).toBe(true)
    expect(validSurfaceBlend({ ...made, accepted: true })).toBe(false)
  })

  it('goes evenly between the edges whatever the length of the surfaces', () => {
    const middle = (length: number) => {
      const o = options(strip(-length, 0, 0), strip(10, 10 + length, 0))
      const made = blendSurfaces(o)
      return evaluateNurbsSurface(made.patches[0]!, 0.5, 0.25).point[1]!
    }
    expect(middle(1)).toBeCloseTo(2.5, 9)
    expect(middle(400)).toBeCloseTo(2.5, 9)
  })

  it('refuses edges that touch, points and a wild tension', () => {
    const a = strip(0, 10, 0)
    expect(() => blendGains(options(a, strip(10, 20, 0)))).toThrow('SURFACE_BLEND_EDGES')
    const point = strip(15, 25, 0)
    point.controlPoints.forEach(row => (row[1] = [...row[0]!]))
    expect(() => blendGains(options(a, point))).toThrow('SURFACE_BLEND_EDGES')
    expect(() => blendSurfaces({ ...options(a, strip(15, 25, 0)), tension: [0, 1] })).toThrow('SURFACE_BLEND_TENSION')
    const made = blendSurfaces(options(a, strip(15, 25, 0)))
    expect(validSurfaceBlend({ ...made, patches: [] })).toBe(false)
    expect(validSurfaceBlend({ ...made, quality: null })).toBe(false)
  })
})
