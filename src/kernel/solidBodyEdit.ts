import { parseDirectDocument, type DirectDocument } from '../app/directModeling'
import { expectIndependentGeometry } from '../app/directHistoryGuards'
import { pushPullFace, bevelBrepBody, shellSolid, splitSolid } from '../app/directSolidTools'
import {
  miterShell,
  openRimG2Body,
  openRimG2Strip,
  roundedRimG2Body,
  roundedRimG2Candidate,
  tessellateNurbsBrep,
} from './geometry/brep'
import { solidExactEdgeFeature } from './solidExactEdgeFeature'
import { stringifyMeshJson } from '../exchange/meshJson'
import { drillSolidHole } from './solidHole'
import type { SolidHoleOptions } from './solidHoleOptions'
import type { SolidBodyEditOperation } from './solidBodyEditOperation'
export { isSolidBodyEdit, type SolidBodyEditOperation } from './solidBodyEditOperation'
export interface SolidBodyEditOptions extends Partial<SolidHoleOptions> {
  operation: SolidBodyEditOperation
  id: string
  face: number
  edges: number[]
  openings: number[]
  /** Explicit B-rep wall request. Unqualified mesh selections keep the legacy route. */
  shellDirection?: 'inward' | 'outward'
  openingIds?: string[]
  segments: number
  distance: number
  radius: number
  endRadius: number
  previewSurfaceId?: string
  filletMode:
    | 'constant'
    | 'variable'
    | 'corner'
    | 'open-rim-g2-preview'
    | 'open-rim-g2-body'
    | 'rounded-rim-g2-preview'
    | 'rounded-rim-g2-body'
  axis: 'x' | 'y' | 'z'
}
/** Worker-owned snapshot; the source document and its body identities are preserved. */
export function applySolidBodyEdit(document: DirectDocument, p: SolidBodyEditOptions): DirectDocument {
  const d = parseDirectDocument(stringifyMeshJson(document)),
    index = d.bodies.findIndex(b => b.id === p.id),
    b = d.bodies[index]
  if (!b) throw Error('Select an existing body.')
  if (p.operation !== 'edge-fillet' || p.filletMode !== 'open-rim-g2-preview') expectIndependentGeometry(b)
  switch (p.operation) {
    case 'push':
      d.bodies[index] = pushPullFace(b, p.face, p.distance)
      break
    case 'hole':
      d.bodies[index] = drillSolidHole(b, p.face, p)
      break
    case 'chamfer':
    case 'edge-fillet': {
      if (p.filletMode === 'rounded-rim-g2-preview' || p.filletMode === 'rounded-rim-g2-body') {
        if (p.operation !== 'edge-fillet' || !b.brep || p.edges.length !== 1)
          throw Error('Select a contact rail of a rounded rim')
        const rebuild = p.filletMode === 'rounded-rim-g2-body' ? roundedRimG2Body : roundedRimG2Candidate
        const brep = rebuild(b.brep, p.edges[0]!)
        d.bodies[index] = { ...b, brep, mesh: tessellateNurbsBrep(brep, 12) }
        break
      }
      if (p.filletMode === 'open-rim-g2-body') {
        if (p.operation !== 'edge-fillet' || !b.brep || p.edges.length !== 1)
          throw Error('Select one open B-rep edge for the G2 body.')
        const brep = openRimG2Body(b.brep, p.edges[0]!, [p.radius, p.endRadius])
        d.bodies[index] = { ...b, brep, mesh: tessellateNurbsBrep(brep, 12) }
        break
      }
      if (p.filletMode === 'open-rim-g2-preview') {
        if (p.operation !== 'edge-fillet' || !b.brep || p.edges.length !== 1 || !p.previewSurfaceId)
          throw Error('Select one open B-rep edge for the G2 preview.')
        const surface = openRimG2Strip(b.brep, p.edges[0]!, p.radius)
        d.surfaces = [
          ...(d.surfaces ?? []),
          { id: p.previewSurfaceId, name: 'G2', surface, segmentsU: 12, segmentsV: 32 },
        ]
        break
      }
      const kind = p.operation === 'chamfer' ? 'chamfer' : 'fillet'
      d.bodies[index] = b.brep
        ? solidExactEdgeFeature(b, p.edges, p.radius, kind, 'brep', { mode: p.filletMode, endRadius: p.endRadius }).body
        : bevelBrepBody(b, p.edges, p.radius, kind, p.segments)
      break
    }
    case 'shell':
      if (p.shellDirection !== undefined) {
        if (!b.brep || b.instance || b.livePattern || b.exactFullRound)
          throw Error('Select an independent B-rep solid for the shell.')
        if (
          p.openingIds &&
          (p.openingIds.length !== p.openings.length ||
            p.openingIds.some((id, i) => !id || b.brep?.topologyIds?.faces[p.openings[i]!] !== id))
        )
          throw Error('The selected B-rep openings have changed. Select them again.')
        const { model: brep } = miterShell(b.brep, p.openings, p.distance, p.shellDirection)
        d.bodies[index] = { ...b, brep, mesh: tessellateNurbsBrep(brep, 12) }
      } else {
        d.bodies[index] = shellSolid(b, p.openings, p.distance)
      }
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
