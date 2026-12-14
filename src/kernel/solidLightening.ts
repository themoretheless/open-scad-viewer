import { cadCandidateActive } from './cadCandidate'
import { normalizePolygonMesh } from './geometry/polygon'
import { callGeometryRust } from './geometry/kernel'
import type { DirectBody } from '../app/directModeling'
export type LighteningPattern =
  'bone' | 'spatial' | 'bcc' | 'octet' | 'isogrid' | 'grid' | 'triangles' | 'honeycomb' | 'web'
export function isSpatialPattern(pattern: LighteningPattern | undefined): boolean {
  return pattern === 'bone' || pattern === 'spatial' || pattern === 'bcc' || pattern === 'octet'
}
export interface LighteningOptions {
  pattern: LighteningPattern
  axis: 'x' | 'y' | 'z'
  cell: number
  rib: number
  rim: number
  bottom: number
  top: number
  seed: number
  jitter: number
  lineWidth: number
  perimeters: number
  skin?: number
  step?: number
  openTop?: boolean
  diagonals?: boolean
  wallDepth?: number
  keepCore?: boolean
}
type P = [number, number]
export function lighteningCells(min: P, max: P, o: LighteningOptions): P[][] {
  return callGeometryRust('cad_lightening_cells', {
    min,
    max,
    pattern: o.pattern,
    cell: o.cell,
    rib: o.rib,
    seed: o.seed,
    jitter: o.jitter,
  })
}
export function latticeComponents(b: DirectBody, positiveOnly = false): number {
  return callGeometryRust('cad_lattice_components', { mesh: b.mesh, positiveOnly })
}
type SpatialGraphResult = { nodes: number[][]; edges: number[][] }
export function spatialGraph(body: DirectBody, o: LighteningOptions): SpatialGraphResult {
  return callGeometryRust<SpatialGraphResult>('cad_spatial_graph', { mesh: body.mesh, options: o })
}

function validate(o: LighteningOptions) {
  if (
    ![o.cell, o.rib, o.rim, o.bottom, o.top, o.seed, o.jitter, o.lineWidth, o.perimeters].every(Number.isFinite) ||
    o.cell <= 0 ||
    o.rib <= 0 ||
    o.rib >= o.cell / 2 ||
    o.rim < 0 ||
    o.bottom < 0 ||
    o.top < 0 ||
    o.jitter < 0 ||
    o.jitter > 1 ||
    !Number.isInteger(o.seed) ||
    o.lineWidth <= 0 ||
    !Number.isInteger(o.perimeters) ||
    o.perimeters < 1 ||
    o.perimeters > 8
  )
    throw Error('Check cell size, rib width, borders, seed and print settings. Rib must be smaller than half a cell.')
  if (o.rib + 1e-6 < o.lineWidth * o.perimeters)
    throw Error(
      'Rib is thinner than the requested number of extrusion lines. Increase rib width or change the print settings.',
    )
}

function admission(b: DirectBody, o: LighteningOptions) {
  if (b.livePattern || b.exactFullRound || b.featureHistory || b.instance)
    throw Error('Detach instances or edit the retained feature before lightening.')
  if (b.directJournal && !b.brep) throw Error('Direct history requires its exact B-rep.')
  if (b.brep && !cadCandidateActive) throw Error('Exact B-rep lightening requires the CAD candidate.')
  if (b.brep && isSpatialPattern(o.pattern)) throw Error('Select a planar pattern for an exact B-rep.')
}

export function lightenSolid(body: DirectBody, o: LighteningOptions): DirectBody {
  validate(o)
  admission(body, o)
  const next = callGeometryRust<DirectBody>('cad_lightening', { ...o, body })
  normalizePolygonMesh(next.mesh)
  return next
}

/** One kernel transaction for the complete ordered selection. */
export function lightenSolids(bodies: DirectBody[], o: LighteningOptions): DirectBody[] {
  validate(o)
  if (!bodies.length || new Set(bodies.map(b => b.id)).size !== bodies.length) throw Error('Select distinct bodies.')
  for (const body of bodies) admission(body, o)
  // Older release artifacts only implement the mesh-only single body contract.
  if (!cadCandidateActive) return bodies.map(body => lightenSolid(body, o))
  const next = callGeometryRust<DirectBody[]>('cad_lightening', { ...o, bodies })
  if (
    !Array.isArray(next) ||
    next.length !== bodies.length ||
    !next.every((b, i) => b.id === bodies[i]!.id && (!bodies[i]!.brep || (!!b.brep && !!b.directJournal)))
  )
    throw Error('The lightening result does not match the selected bodies.')
  for (const b of next) normalizePolygonMesh(b.mesh)
  return next
}
