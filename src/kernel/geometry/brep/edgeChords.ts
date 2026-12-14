import type { BrepGearSpec, BrepMesh, NurbsBrep } from './core'
import type { BoreTube } from './boreFinish'
import { callGeometryRust } from '../kernel'
import { cadCandidateActive } from '../../cadCandidate'

export interface EdgeSampling {
  edgeIds: string[]
  divisions: number[]
  edgeBoundsMm: number[]
  requestedToleranceMm: number
  maximumErrorMm: number
  cells: number
  interiorCertified: false
}
type Point = [number, number, number]
export interface EdgeChordOptions {
  segments?: number
  maxCells?: number
  parallelPairs?: [number, number][]
  includePoints?: boolean
}
export interface EdgeChordReport extends EdgeSampling {
  polylines?: Point[][]
  parameters?: number[][]
}

export function edgeChords(
  model: NurbsBrep | BoreTube | ({ kind: 'gear' } & BrepGearSpec),
  edgeToleranceMm: number,
  options: EdgeChordOptions = {},
): EdgeChordReport {
  if (!cadCandidateActive) throw Error('Verified edge sampling requires the CAD candidate.')
  return callGeometryRust('brep_edge_chords', { ...options, model, edgeToleranceMm })
}

/** The vertex array starts with authored vertices followed by the interior
 * samples of each non-degenerate edge in source order, then face interiors.
 * These are the same positions used by both incident faces. */
export function meshEdgeLines(m: NurbsBrep, mesh: BrepMesh, tolerance: number, expected?: Point[][]): Point[][] {
  const r = mesh.edgeSampling,
    ids = m.topologyIds?.edges
  const count = m.edges.length
  if (
    !r ||
    !ids ||
    ids.length !== count ||
    !count ||
    r.interiorCertified !== false ||
    !Number.isFinite(tolerance) ||
    tolerance <= 0 ||
    r.requestedToleranceMm !== tolerance ||
    !Number.isSafeInteger(r.cells) ||
    r.cells < 1 ||
    r.cells > 1000000 ||
    ![r.edgeIds, r.edgeBoundsMm, r.divisions].every(a => Array.isArray(a) && a.length === count)
  )
    throw Error('Missing edge sampling report.')
  const xyz = mesh.positions
  let offset = m.vertices.length,
    maximum = 0,
    cells = 0
  const lines: Point[][] = []
  function read(i: number): Point {
    if (!Number.isSafeInteger(i) || i < 0 || 3 * i + 2 >= xyz.length) throw Error('Missing boundary position.')
    return [xyz[3 * i]!, xyz[3 * i + 1]!, xyz[3 * i + 2]!]
  }
  function compare(p: Point, q: Point | undefined) {
    if (!q || p.some((v, i) => !Number.isFinite(v) || v !== q[i])) throw Error('Edge position mismatch.')
  }
  for (let i = 0; i < m.vertices.length; i++) compare(read(i), m.vertices[i]!.point)
  for (let i = 0; i < count; i++) {
    const e = m.edges[i]!,
      n = r.divisions[i]!,
      bound = r.edgeBoundsMm[i]!
    if (
      r.edgeIds[i] !== ids[i] ||
      !Number.isFinite(bound) ||
      bound < 0 ||
      bound > tolerance ||
      !Number.isSafeInteger(n) ||
      n < 1 ||
      n > 512
    )
      throw Error('Invalid edge sampling report.')
    maximum = Math.max(maximum, bound)
    cells += n
    if (cells + count > 480000) throw Error('Exceeded boundary position budget.')
    if (e.degenerate) continue
    const line = [read(e.vertices[0])]
    for (let j = 1; j < n; j++) line.push(read(offset++))
    line.push(read(e.vertices[1]))
    if (expected) {
      const other = expected[lines.length]
      if (other?.length !== line.length) throw Error('Unexpected edge sample count.')
      line.forEach((p, j) => compare(p, other[j]))
    }
    lines.push(line)
  }
  if (maximum !== r.maximumErrorMm || cells > r.cells || (expected && expected.length !== lines.length))
    throw Error('Inconsistent edge sampling totals.')
  return lines
}
