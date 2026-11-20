import { parseDirectDocument, type DirectDocument } from '../app/directModeling'
import { pushPullFace, bevelBrepBody, shellSolid, splitSolid } from '../app/directSolidTools'
import { checkedPlanarRim, openRimG2Strip, planarRimCandidate, tessellateNurbsBrep } from './geometry/brep'
import { solidExactEdgeFeature } from './solidExactEdgeFeature'
import { stringifyMeshJson } from '../exchange/meshJson'
export type SolidBodyEditOperation = 'push' | 'chamfer' | 'edge-fillet' | 'shell' | 'split'
export interface SolidBodyEditOptions {
  operation: SolidBodyEditOperation
  id: string
  face: number
  edges: number[]
  openings: number[]
  segments: number
  distance: number
  radius: number
  previewSurfaceId?: string
  endRadius: number
  filletMode: 'constant' | 'variable' | 'corner' | 'planar-rim-preview' | 'open-rim-g2-preview' | 'planar-rim'
  axis: 'x' | 'y' | 'z'
}
export function isSolidBodyEdit(operation: unknown): operation is SolidBodyEditOperation {
  return ['push', 'chamfer', 'edge-fillet', 'shell', 'split'].includes(String(operation))
}
/** Worker-owned snapshot; the source document and its body identities are preserved. */
export function applySolidBodyEdit(document: DirectDocument, p: SolidBodyEditOptions): DirectDocument {
  const d = parseDirectDocument(stringifyMeshJson(document)),
    index = d.bodies.findIndex(b => b.id === p.id),
    b = d.bodies[index]
  if (!b) throw Error('Select an existing body.')
  switch (p.operation) {
    case 'push':
      d.bodies[index] = pushPullFace(b, p.face, p.distance)
      break
    case 'chamfer':
    case 'edge-fillet': {
      if (p.filletMode === 'open-rim-g2-preview') {
        if (p.operation !== 'edge-fillet' || !b.brep || p.edges.length !== 1 || !p.previewSurfaceId)
          throw Error('Select one open B-rep edge for the G2 preview.')
        const surface = openRimG2Strip(b.brep, p.edges[0]!, p.radius)
        d.surfaces = [...(d.surfaces ?? []), { id: p.previewSurfaceId, name: 'G2', surface, segmentsU: 12, segmentsV: 32 }]
        break
      }
      const planar = p.filletMode === 'planar-rim-preview' || p.filletMode === 'planar-rim'
      if (planar && p.operation === 'edge-fillet') {
        if (!b.brep) throw Error('Select the outer rim of a B-rep body.')
        const buildRim = p.filletMode === 'planar-rim' ? checkedPlanarRim : planarRimCandidate
        const brep = buildRim(b.brep, p.edges, p.radius)
        d.bodies[index] = { ...b, brep, mesh: tessellateNurbsBrep(brep, 12) }
        break
      }
      const kind = p.operation === 'chamfer' ? 'chamfer' : 'fillet'
      d.bodies[index] = b.brep
        ? solidExactEdgeFeature(b, p.edges, p.radius, kind, 'brep', { mode: p.filletMode === 'variable' || p.filletMode === 'corner' ? p.filletMode : 'constant', endRadius: p.endRadius }).body
        : bevelBrepBody(b, p.edges, p.radius, kind, p.segments)
      break
    }
    case 'shell':
      d.bodies[index] = shellSolid(b, p.openings, p.distance)
      break
    case 'split': {
      const pair = splitSolid(b, p.axis === 'x' ? [1, 0, 0] : p.axis === 'y' ? [0, 1, 0] : [0, 0, 1], p.distance)
      pair[1].id = 'preview-split'
      d.bodies[index] = pair[0]
      d.bodies.push(pair[1])
      break
    }
    default:
      throw Error('Unsupported body edit.')
  }
  return parseDirectDocument(stringifyMeshJson(d))
}
