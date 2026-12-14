import { cadCandidateActive } from '../kernel/cadCandidate'
import { createNurbsSurfaceEvaluator, type NurbsSurface } from '../kernel/nurbsSurface'
import { evaluateNurbsDerivatives, type ChartSample } from '../kernel/geometry/nurbsDerivatives'
import { tessellateNurbsSurface, type NurbsMesh, type NurbsPatchChart } from '../kernel/geometry/tessellation'

type Vec = [number, number, number]
type Limit = 'left' | 'right'
function chart(knots: number[], degree: number, welded: boolean, first: number[][], last: number[][]) {
  const lo = knots[degree]!,
    hi = knots[knots.length - degree - 1]!,
    span = hi - lo
  const corner = new Map<number, number>()
  // The tessellator stores denormalized UVs, which need not round back
  // to identical knot bits after translation and scaling.
  for (let i = degree + 1; i < knots.length - 1 - degree; i++) {
    const k = knots[i]!
    if (k !== lo && k !== hi && knots[i + degree - 1] === k) {
      corner.set(k, k)
      corner.set(lo + ((k - lo) / span) * span, k)
    }
  }
  const constant = (points: number[][]) => points.every(p => p.every((v, i) => v === points[0]![i]))
  const poleLo = constant(first),
    poleHi = constant(last)
  const pole = (x: number) => (poleLo && x === lo) || (poleHi && (x === hi || x === lo + span))
  const delta = (x: number) => (welded && Math.abs(x) > span * 0.5 ? x - Math.sign(x) * span : x)
  function midpoint(a: number, b: number) {
    const m = a + delta(b - a) * 0.5
    return m < lo ? m + span : m > hi ? m - span : m
  }
  function resolve(x: number, a: number, b: number, collapsed: boolean, otherPole: boolean) {
    const toward = delta(a - x) + delta(b - x)
    if (otherPole) return { value: midpoint(a, b), code: 0 }
    // At an apex the normal is undefined. Sample the adjacent sector for
    // display only, keeping both the pole and the analytic API unchanged.
    if (collapsed) return { value: x + toward * 1e-6, code: 0 }
    if (x === lo || x === hi || x === lo + span) {
      const end = welded ? toward < 0 : x !== lo
      return { value: end ? hi : lo, code: end ? 3 : 0 }
    }
    const knot = corner.get(x)
    if (knot === undefined) return { value: x, code: 0 }
    const side: Limit = toward < 0 ? 'left' : 'right'
    // The pinned evaluator has no explicit side selection at C0 knots.
    // Its preview alone uses a nearby interior normal on that same span.
    if (!cadCandidateActive) return { value: knot + toward * 1e-7, code: toward < 0 ? 1 : 2 }
    return { value: knot, side, code: toward < 0 ? 1 : 2 }
  }
  return { resolve, pole }
}

function normalSamples(surface: NurbsSurface, samples: ChartSample[]) {
  if (!cadCandidateActive) {
    const evaluator = createNurbsSurfaceEvaluator(surface)
    try {
      return samples.map(({ u, v }) => evaluator(u, v).normal)
    } finally {
      evaluator.dispose()
    }
  }
  const output: (Vec | null)[] = []
  for (let i = 0; i < samples.length; i += 4096) {
    output.push(...evaluateNurbsDerivatives({ kind: 'normals', surface, samples: samples.slice(i, i + 4096) }).values)
  }
  return output
}

/** Use the differential normal at each corner of a single chart. This
 * neither welds unrelated faces nor changes a position, index, or facet ID. */
export function shadeNurbsChart(surface: NurbsSurface, mesh: NurbsMesh, vertices: Float32Array) {
  const { indices, uv } = mesh
  if (!uv || indices.length === 0 || mesh.sharedPatchVertices || mesh.report.construction !== 'sampled_surface') return
  if (uv.length * 3 !== mesh.positions.length * 2 || vertices.length !== 6 * indices.length)
    throw Error('Invalid surface UV correspondence')
  shade(surface, indices, uv, mesh.report.parameterSeamsWelded, vertices)
}

function shade(
  surface: NurbsSurface,
  indices: ArrayLike<number>,
  uv: ArrayLike<number>,
  seams: NurbsPatchChart['seams'] | undefined,
  vertices: Float32Array,
) {
  const net = surface.controlPoints
  const U = chart(surface.knotsU, surface.degreeU, !!seams?.u, net[0]!, net.at(-1)!)
  const V = chart(
    surface.knotsV,
    surface.degreeV,
    !!seams?.v,
    net.map(r => r[0]!),
    net.map(r => r.at(-1)!),
  )
  const cache = new Map<number, number>()
  const slots = new Uint32Array(indices.length)
  const samples: ChartSample[] = []
  for (let i = 0; i < indices.length; i += 3) {
    for (let j = 0; j < 3; j++) {
      const a = indices[i + j]! * 2,
        b = indices[i + ((j + 1) % 3)]! * 2,
        c = indices[i + ((j + 2) % 3)]! * 2
      const u = uv[a]!,
        v = uv[a + 1]!
      const poleU = U.pole(u),
        poleV = V.pole(v)
      // At a collapsed edge the surviving UV of a welded pole belongs to
      // one arbitrary sector. It cannot identify its neighbours' seam side.
      const x = U.resolve(u, V.pole(uv[b + 1]!) ? u : uv[b]!, V.pole(uv[c + 1]!) ? u : uv[c]!, poleU, poleV)
      const y = V.resolve(v, U.pole(uv[b]!) ? v : uv[b + 1]!, U.pole(uv[c]!) ? v : uv[c + 1]!, poleV, poleU)
      const key = a * 8 + 4 * x.code + y.code
      let slot = poleU || poleV ? undefined : cache.get(key)
      if (slot === undefined) {
        slot = samples.length
        if (!poleU && !poleV) cache.set(key, slot)
        samples.push({
          u: x.value,
          v: y.value,
          ...(x.side ? { sideU: x.side } : {}),
          ...(y.side ? { sideV: y.side } : {}),
        })
      }
      slots[i + j] = slot
    }
  }
  const values = normalSamples(surface, samples)
  for (let i = 0; i < slots.length; i++) {
    const normal = values[slots[i]!]
    if (!normal) continue
    const n = i * 6 + 3
    const dot = vertices[n]! * normal[0] + vertices[n + 1]! * normal[1] + vertices[n + 2]! * normal[2]
    if (Math.abs(dot) < 1e-8) continue
    // Closed shells may be reversed by the volume-oriented tessellator.
    const sign = dot < 0 ? -1 : 1
    for (let j = 0; j < 3; j++) vertices[n + j] = sign * normal[j]!
  }
}

// Legacy embedded modules only expose a welded set. Recover the parameters
// of each original chart from that same module and check corner positions
// against the welded order before evaluating any display normals.
function recoverCharts(surfaces: NurbsSurface[], mesh: NurbsMesh, segments: number) {
  const charts: NurbsPatchChart[] = []
  const lo = [Infinity, Infinity, Infinity],
    hi = lo.map(() => -Infinity)
  let magnitude = 1
  for (let i = 0; i < mesh.positions.length; i++) {
    const x = mesh.positions[i]!,
      axis = i % 3
    lo[axis] = Math.min(lo[axis]!, x)
    hi[axis] = Math.max(hi[axis]!, x)
    magnitude = Math.max(magnitude, Math.abs(x))
  }
  const tolerance = 2 * (Math.hypot(...hi.map((x, i) => x - lo[i]!)) * 1e-10 + magnitude * Number.EPSILON * 32)
  let offset = 0
  for (const surface of surfaces) {
    const part = tessellateNurbsSurface(surface, { segmentsU: segments, segmentsV: segments, maxTriangles: 20000 })
    const { indices, uv } = part,
      seams = part.report.parameterSeamsWelded
    if (!uv || !seams || offset + indices.length > mesh.indices.length) throw Error('Missing local patch parameters')
    for (const i of indices) {
      const welded = mesh.indices[offset++]!
      for (let axis = 0; axis < 3; axis++)
        if (Math.abs(part.positions[i * 3 + axis]! - mesh.positions[welded * 3 + axis]!) > tolerance)
          throw Error('Mismatched patch position')
    }
    charts.push({ indices, uv, seams })
  }
  return charts
}

/** The same welded vertex may have several different UVs. Retain the
 * triangle order produced by the kernel, independent of shared face IDs. */
export function shadeNurbsPatches(surfaces: NurbsSurface[], mesh: NurbsMesh, vertices: Float32Array) {
  if (mesh.sharedPatchVertices || !mesh.patchSegments || mesh.indices.length === 0) return
  if (!mesh.charts && typeof mesh.patchSegments !== 'number') throw Error('Patch resolution requires an updated kernel')
  const charts = mesh.charts ?? recoverCharts(surfaces, mesh, mesh.patchSegments as number)
  if (charts.length !== surfaces.length || vertices.length !== 6 * mesh.indices.length)
    throw Error('Missing NURBS patch chart')
  let at = 0
  for (let i = 0; i < charts.length; i++) {
    const { indices, uv, seams } = charts[i]!
    const end = at + 6 * indices.length
    if (end > vertices.length || indices.length % 3 || uv.length % 2) throw Error('Invalid NURBS patch chart')
    for (let j = 0; j < indices.length; j++) {
      const k = indices[j]!
      if (!Number.isInteger(k) || k < 0 || k >= uv.length / 2) throw Error('Invalid NURBS patch UV index')
    }
    shade(surfaces[i]!, indices, uv, seams, vertices.subarray(at, end))
    at = end
  }
  if (at !== vertices.length) throw Error('Incomplete NURBS patch correspondence')
}
