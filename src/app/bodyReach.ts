import { decomposeNurbsCurve, evaluateNurbsCurvePoints, splitNurbsCurve } from '../kernel/nurbsCurve'
import { createNurbsSurfaceEvaluator, decomposeNurbsSurface } from '../kernel/nurbsSurface'
import type { NurbsBrep } from '../kernel/geometry/brep'

type Point = readonly number[]
type Face = NurbsBrep['faces'][number]
type Curve = NurbsBrep['edges'][number]['curve']
type Box = [number, number, number, number]
type Evaluate = ReturnType<typeof createNurbsSurfaceEvaluator>

const MAX_HALVES = 64
/** Steps of the grid on which a surface patch is searched for level points. */
const GRID = 8
const TRIM_POINTS = 32

const dot = (a: Point, b: Point) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
const highest = (points: readonly Point[], n: Point) => points.reduce((best, p) => Math.max(best, dot(p, n)), -Infinity)

/**
 * The height of an edge when it rises over `known`, else `known`. The poles of a part bound it, so the highest part is
 * halved until its poles add nothing.
 */
function edgeTop(curve: Curve, n: Point, known: number, slack: number): number {
  if (highest(curve.controlPoints, n) <= known + slack) return known
  let height = known
  const part = (piece: Curve) => {
    const { controlPoints: poles } = piece
    height = Math.max(height, dot(poles[0]!, n), dot(poles.at(-1)!, n))
    return { piece, top: highest(poles, n) }
  }
  const parts = decomposeNurbsCurve(curve).map(({ curve: piece }) => part(piece))
  for (let i = 0; i < MAX_HALVES; i++) {
    parts.sort((a, b) => a.top - b.top)
    const next = parts.pop()
    if (!next || next.top <= height + slack) break
    const { knots, degree, controlPoints } = next.piece
    const middle = (knots[degree]! + knots[controlPoints.length]!) / 2
    parts.push(...splitNurbsCurve(next.piece, middle).map(part))
  }
  return height
}

/** Along a ruling the height changes one way only, so a surface made of them is highest on its boundary. */
const ruled = ({ degreeU, degreeV, controlPoints }: Face['surface']) =>
  (degreeU === 1 && controlPoints.length === 2) || (degreeV === 1 && controlPoints[0]!.length === 2)

/** Newton steps to a level point of a surface; null when it has none nearby. */
function levelPoint(evaluate: Evaluate, n: Point, start: Point): { uv: Point; height: number } | null {
  let [u, v] = [start[0]!, start[1]!]
  for (let i = 0; i < 20; i++) {
    const at = evaluate(u, v)
    if (!at.du || !at.dv || !at.duu || !at.duv || !at.dvv) return null
    const gu = dot(at.du, n),
      gv = dot(at.dv, n)
    // The slope over the surface is what counts, not the one over its parameters.
    if (Math.abs(gu) <= 1e-9 * Math.hypot(...at.du) && Math.abs(gv) <= 1e-9 * Math.hypot(...at.dv))
      return { uv: [u, v], height: dot(at.point, n) }
    const a = dot(at.duu, n),
      b = dot(at.duv, n),
      c = dot(at.dvv, n),
      det = a * c - b * b
    if (!(det > 0) || a >= 0) return null
    u = Math.min(at.domainU[1], Math.max(at.domainU[0], u - (c * gu - b * gv) / det))
    v = Math.min(at.domainV[1], Math.max(at.domainV[0], v - (a * gv - b * gu) / det))
  }
  return null
}

/** Trims of a face as polygons in the parameters of its surface. */
const trims = (brep: NurbsBrep, face: Face) =>
  [face.outer, ...face.holes].map(loop =>
    brep.loops[loop]!.coedges.flatMap(({ pcurve }) => {
      const low = pcurve.knots[pcurve.degree]!,
        high = pcurve.knots[pcurve.controlPoints.length]!
      const at = Array.from({ length: TRIM_POINTS }, (_, i) => low + ((high - low) * i) / TRIM_POINTS)
      return evaluateNurbsCurvePoints(pcurve, at)
    }),
  )

/** Whether a point lies inside the trims, holes left out. */
const inside = (loops: readonly Point[][], [x, y]: Point) =>
  loops.reduce(
    (odd, loop) =>
      loop.reduce((state, p, i) => {
        const q = loop[(i + 1) % loop.length]!
        const crosses = p[1]! > y! !== q[1]! > y!
        return crosses && x! < p[0]! + ((y! - p[1]!) * (q[0]! - p[0]!)) / (q[1]! - p[1]!) ? !state : state
      }, odd),
    false,
  )

/** Grid points of a patch that no neighbour rises over. */
function crests(evaluate: Evaluate, n: Point, [u0, u1, v0, v1]: Box): Point[] {
  const uv = (i: number, j: number) => [u0 + ((u1 - u0) * i) / GRID, v0 + ((v1 - v0) * j) / GRID]
  const all = Array.from({ length: GRID + 1 }, (_, i) =>
    Array.from({ length: GRID + 1 }, (_, j) => {
      const [u, v] = uv(i, j)
      return dot(evaluate(u!, v!).point, n)
    }),
  )
  const near = [-1, 0, 1]
  return all.flatMap((row, i) =>
    row.flatMap((h, j) =>
      near.every(a => near.every(b => (all[i + a]?.[j + b] ?? -Infinity) <= h)) ? [uv(i, j)] : [],
    ),
  )
}

/** The height of a face at a top inside it when that rises over `known`, else `known`. */
function faceTop(brep: NurbsBrep, face: Face, n: Point, known: number, slack: number): number {
  const over = (surface: Face['surface']) => highest(surface.controlPoints.flat(), n) > known + slack
  if (ruled(face.surface) || !over(face.surface)) return known
  const loops = trims(brep, face)
  const [low, high] = [Math.min, Math.max].map(pick =>
    [0, 1].map(k => loops[0]!.reduce((best, p) => pick(best, p[k]!), loops[0]![0]![k]!)),
  ) as [number[], number[]]
  const evaluate = createNurbsSurfaceEvaluator(face.surface)
  try {
    let height = known
    for (const patch of decomposeNurbsSurface(face.surface).filter(over)) {
      const { knotsU, knotsV, degreeU, degreeV, controlPoints } = patch
      const box: Box = [
        Math.max(low[0]!, knotsU[degreeU]!),
        Math.min(high[0]!, knotsU[controlPoints.length]!),
        Math.max(low[1]!, knotsV[degreeV]!),
        Math.min(high[1]!, knotsV[controlPoints[0]!.length]!),
      ]
      if (box[0] >= box[1] || box[2] >= box[3]) continue
      for (const start of crests(evaluate, n, box)) {
        const level = levelPoint(evaluate, n, start)
        if (level && level.height > height && inside(loops, level.uv)) height = level.height
      }
    }
    return height
  } finally {
    evaluate.dispose()
  }
}

/**
 * How far a body goes along a unit direction. A top lies in a corner, on an edge or at a level point inside a curved
 * face; edges and faces whose poles stay under the known height are left out. `positions` are mesh points of the body:
 * the answer is never under them.
 */
export function bodyReach(brep: NurbsBrep, positions: ArrayLike<number>, direction: Point): number {
  let height = highest(
    brep.vertices.map(({ point }) => point),
    direction,
  )
  let size = Math.abs(height)
  for (let i = 0; i + 2 < positions.length; i += 3) {
    const h = dot([positions[i]!, positions[i + 1]!, positions[i + 2]!], direction)
    height = Math.max(height, h)
    size = Math.max(size, Math.abs(h))
  }
  const slack = Math.max(1e-8, 1e-12 * size)
  for (const { curve, degenerate } of brep.edges) if (!degenerate) height = edgeTop(curve, direction, height, slack)
  for (const face of brep.faces) height = faceTop(brep, face, direction, height, slack)
  return height
}
