import type { NurbsSurface } from '../../src/kernel/nurbsSurface'
/** Non-planar rational caps with two internal knots in the reverse-clock
 * direction and a common oblique ruling along [2,-1,16]. */
export function section(z: number): NurbsSurface {
  const u = [0, 1, 5, 8],
    v = [0, 1, 3, 6, 8]
  return {
    degreeU: 2,
    degreeV: 2,
    knotsU: [-2, -2, -2, -1, 2, 2, 2],
    knotsV: [3, 3, 3, 4, 5, 7, 7, 7],
    controlPoints: u.map(x => v.map(y => [x + z / 8, y - z / 16, z + (x * y) / 128])),
    weights: u.map((_, i) => v.map((_, j) => 1 + ((i + j) % 3) / 64)),
  }
}

/** A biquadratic saddle and its optional cutter. The common seam with
 * the original surface is v = 1/4 + u(1-u). */
export function saddle(z: number, cut = false): NurbsSurface {
  const k = [0, 0, 0, 1, 1, 1],
    grid = [0, 1, 2]
  return {
    degreeU: 2,
    degreeV: 2,
    knotsU: k,
    knotsV: [...k],
    controlPoints: grid.map(i =>
      grid.map(j => [4 * i, 4 * j, z + (i * j) / 16 + (cut ? j / 2 - [0.25, 0.75, 0.25][i]! : 0)]),
    ),
    weights: grid.map(() => grid.map(() => 1)),
  }
}

export function circularTool(): NurbsSurface {
  const t = saddle(3)
  const q = [0.25, -0.25, 0.25]
  for (const [i, row] of t.controlPoints.entries())
    for (const [j, p] of row.entries()) p[2] = p[2]! + q[i]! + q[j]! - 1 / 16
  return t
}
