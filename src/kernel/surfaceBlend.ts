import type { NurbsSurface } from './nurbsSurface'
import type { SurfaceJetBoundary } from './nurbsConstructors'
import { callNurbsRust } from './geometry/nurbs'

export interface SurfaceBlendOptions {
  a: NurbsSurface
  b: NurbsSurface
  boundaries: [SurfaceJetBoundary, SurfaceJetBoundary]
  /** Whether the edge of B runs against the edge of A. */
  reverse: boolean
  /** How far the blend follows each surface, about 1 for an even one. */
  tension: [number, number]
}
/** Largest differences at the seams of a blend: millimetres, radians, one over millimetres. */
export interface SurfaceBlendQuality {
  gap: number
  angle: number
  curvature: number
}
export interface SurfaceBlend {
  patches: NurbsSurface[]
  /** Measured at points of both seams; null where a surface has no normal. */
  quality: SurfaceBlendQuality | null
  /** The new surface turns over somewhere between the edges. */
  folds: boolean
  accepted: boolean
}

type Point = [number, number, number]
const BOUNDARIES: SurfaceJetBoundary[] = ['uMin', 'uMax', 'vMin', 'vMax']
const point = (p: readonly number[]): Point => [p[0]!, p[1]!, p[2]!]
const far = (a: Point, b: Point) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2])

/** Control points of an edge and of the row next to it, along the edge. */
function rows(s: NurbsSurface, boundary: SurfaceJetBoundary): [Point[], Point[]] {
  const net = s.controlPoints
  const [nu, nv] = [net.length, net[0]!.length]
  const along = (k: number) => (boundary[0] === 'u' ? net[k]!.map(point) : net.map(row => point(row[k]!)))
  const last = (boundary[0] === 'u' ? nu : nv) - 1
  return boundary.endsWith('Min') ? [along(0), along(1)] : [along(last), along(last - 1)]
}
const ends = (row: Point[]): [Point, Point] => [row[0]!, row[row.length - 1]!]

/** The edges of two surfaces that face each other, and whether they run the same way. */
export function facingBoundaries(
  a: NurbsSurface,
  b: NurbsSurface,
): Pick<SurfaceBlendOptions, 'boundaries' | 'reverse'> {
  let best = Infinity
  let found: Pick<SurfaceBlendOptions, 'boundaries' | 'reverse'> = { boundaries: ['uMax', 'uMin'], reverse: false }
  for (const one of BOUNDARIES)
    for (const other of BOUNDARIES) {
      const [p, q] = ends(rows(a, one)[0])
      const [r, s] = ends(rows(b, other)[0])
      for (const reverse of [false, true]) {
        const way = reverse ? far(p, s) + far(q, r) : far(p, r) + far(q, s)
        if (way < best) {
          best = way
          found = { boundaries: [one, other], reverse }
        }
      }
    }
  return found
}

/** Speeds across both edges that leave them as fast as the way between the edges is long. */
export function blendGains(options: SurfaceBlendOptions): [number, number] {
  const [a, b] = [rows(options.a, options.boundaries[0]), rows(options.b, options.boundaries[1])]
  const [p, q] = ends(a[0])
  const [r, s] = options.reverse ? (ends(b[0]).reverse() as [Point, Point]) : ends(b[0])
  const gap = (far(p, r) + far(q, s)) / 2
  const speed = ([edge, next]: [Point[], Point[]], surface: NurbsSurface, boundary: SurfaceJetBoundary) => {
    const u = boundary[0] === 'u'
    const [degree, knots] = u ? [surface.degreeU, surface.knotsU] : [surface.degreeV, surface.knotsV]
    const n = knots.length
    const whole = knots[n - degree - 1]! - knots[degree]!
    const first = boundary.endsWith('Min')
      ? knots[2 * degree]! - knots[degree]!
      : knots[n - degree - 1]! - knots[n - 2 * degree - 1]!
    const step = edge.reduce((sum, x, i) => sum + far(x, next[i]!), 0) / edge.length
    return ((step * degree) / first) * whole
  }
  const gain = (k: 0 | 1, value: number) => {
    const g = (options.tension[k] * gap) / value
    if (!Number.isFinite(g) || g <= 0)
      throw Error('SURFACE_BLEND_EDGES: the edges touch, or a surface ends in a point there')
    return g
  }
  return [gain(0, speed(a, options.a, options.boundaries[0])), gain(1, speed(b, options.b, options.boundaries[1]))]
}

const smooth = (q: SurfaceBlendQuality) => q.gap <= 1e-6 && q.angle <= 1e-6 && q.curvature <= 1e-5

/** New surfaces between two edges with the same position, tangent plane and curvature. */
export function blendSurfaces(options: SurfaceBlendOptions): SurfaceBlend {
  if (options.tension.some(t => !Number.isFinite(t) || t < 0.1 || t > 10))
    throw Error('SURFACE_BLEND_TENSION: tension must be from 0.1 to 10')
  const { patches, measured } = callNurbsRust<{
    patches: NurbsSurface[]
    measured: { seams: [number, number, number] | null; folds: boolean }
  }>('brep_g2_surface_bridge', {
    a: options.a,
    b: options.b,
    boundaries: options.boundaries,
    gains: blendGains(options),
    reverseU: [false, options.reverse],
    maxPatches: 256,
    tolerances: [1e-6, 1e-6, 1e-5],
    maxCells: 1,
    measureOnly: true,
  })
  const [gap, angle, curvature] = measured.seams ?? [0, 0, 0]
  const quality = measured.seams && { gap, angle, curvature }
  return { patches, quality, folds: measured.folds, accepted: !!quality && smooth(quality) && !measured.folds }
}

export function validSurfaceBlend(value: unknown): value is SurfaceBlend {
  const r = value as SurfaceBlend | null
  const size = (x: unknown) => typeof x === 'number' && Number.isFinite(x) && x >= 0
  return (
    !!r &&
    typeof r.folds === 'boolean' &&
    (r.quality === null || (size(r.quality?.gap) && size(r.quality.angle) && size(r.quality.curvature))) &&
    r.accepted === (!!r.quality && smooth(r.quality) && !r.folds) &&
    Array.isArray(r.patches) &&
    r.patches.length > 0 &&
    r.patches.length <= 256 &&
    r.patches.every(
      s =>
        Number.isSafeInteger(s?.degreeU) &&
        s.degreeV === 5 &&
        Array.isArray(s.knotsU) &&
        Array.isArray(s.knotsV) &&
        Array.isArray(s.controlPoints) &&
        Array.isArray(s.weights) &&
        s.knotsU.length === s.controlPoints.length + s.degreeU + 1 &&
        s.controlPoints.length === s.weights.length &&
        s.controlPoints.every(
          (row, i) =>
            row.length === 6 &&
            s.weights[i]?.length === 6 &&
            row.every(p => p.length === 3 && p.every(Number.isFinite)) &&
            s.weights[i]!.every(w => Number.isFinite(w) && w > 0),
        ),
    )
  )
}
