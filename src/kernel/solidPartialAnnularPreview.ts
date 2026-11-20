import { solidBrepEdgePaths } from './solidBodyEdges'
import { replayCircularRimCandidate } from './solidExactCircularRim'
import { auditCircularRimSeamsCooperatively, type KernelJobCheckpoint } from './geometry/kernelJobs'
import type { DirectBody } from '../app/directModeling'
import { auditCircularRim, auditCircularRimWall, type CircularRimWallOptions, circularRimG2Preview, partialAnnularPreview, tessellateNurbsBrep, type PartialAnnularPreview } from './geometry/brep'

/** Construct display geometry and carry its unresolved qualification explicitly. */
export function solidPartialAnnularPreview(body: DirectBody, edge: number, radius: number) {
  if (!body.brep) throw Error('Select a B-rep body for a circular edge preview.')
  const evidence = partialAnnularPreview(body.brep, edge, radius)
  return displayAnnularPreview(body, evidence)
}

export function solidCircularRimG2Preview(body: DirectBody, edges: number[], setback: number) {
  const sourceBodyIdentity = body.brep?.topologyIds?.bodies[0]
  if (!body.brep || !sourceBodyIdentity) throw Error('Select an identified B-rep body for a circular rim preview.')
  return { ...displayAnnularPreview(body, circularRimG2Preview(body.brep, edges, setback)), sourceBodyIdentity }
}

export function solidAuditCircularRim(body: DirectBody, edges: number[], setback: number) {
  const sourceBodyIdentity = body.brep?.topologyIds?.bodies[0]
  if (!body.brep || !sourceBodyIdentity) throw Error('Select an identified B-rep body for a circular rim audit.')
  return { id: body.id, sourceBodyIdentity, audit: auditCircularRim(body.brep, edges, setback) }
}

export function solidAuditCircularRimWall(
  body: DirectBody, edges: number[], setback: number, options: CircularRimWallOptions,
) {
  const sourceBodyIdentity = body.brep?.topologyIds?.bodies[0]
  if (!body.brep || !sourceBodyIdentity) throw Error('Select an identified B-rep body for a circular rim wall audit.')
  return { id: body.id, sourceBodyIdentity, audit: auditCircularRimWall(body.brep, edges, setback, options) }
}

export async function solidAuditCircularRimSeams(
  body: DirectBody, edges: number[], setback: number, checkpoint: KernelJobCheckpoint,
) {
  const sourceBodyIdentity = body.brep?.topologyIds?.bodies[0]
  if (!body.brep || !sourceBodyIdentity) throw Error('Select an identified B-rep body for a circular rim seam audit.')
  const source = body.brep
  const audit = await auditCircularRimSeamsCooperatively(source, edges, setback, checkpoint)
  const edgeIds = edges.map(edge => source.topologyIds?.edges[edge])
  if (!edgeIds.every((id): id is string => typeof id === 'string'))
    throw Error('Select existing circular rim edges.')
  const unresolvedPaths = audit.unresolvedEdges.length
    ? solidBrepEdgePaths(
        replayCircularRimCandidate({ source, sourceBodyId: sourceBodyIdentity, edgeIds, setback }).model,
        body.id,
        audit.unresolvedEdges,
      ).map(({ index, points }) => ({ index, points }))
    : []
  return { id: body.id, sourceBodyIdentity, audit, unresolvedPaths }
}

function displayAnnularPreview(body: DirectBody, evidence: PartialAnnularPreview) {
  if (evidence.qualification.status !== 'preview-only' || evidence.qualification.commitAllowed !== false)
    throw Error('The circular preview returned an unexpected qualification status.')
  const previewBody: DirectBody = { ...body, brep: evidence.model, mesh: tessellateNurbsBrep(evidence.model, 12) }
  return { body: previewBody, evidence }
}
