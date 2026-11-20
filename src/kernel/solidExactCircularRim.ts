import type { DirectExactCircularRim } from '../app/directExactCircularRim'
import type { DirectBody, DirectDocument } from '../app/directModeling'
import { sameMeshJson } from '../exchange/sameMeshJson'
import { tessellateNurbsBrep, type CircularRimWallOptions, type NurbsBrep } from './geometry/brep'
import { callGeometryRust } from './geometry/kernel'
import { qualifyCircularRimApplication, type CircularRimApplication, type CircularRimRecipe, type KernelJobCheckpoint } from './geometry/kernelJobs'

type ReplayedRim = {
  status: 'replayed-candidate'
  sourceBodyId: string
  edgeIds: string[]
  model: NurbsBrep
  display: NurbsBrep
}

const displayMesh = (display: NurbsBrep) => tessellateNurbsBrep(display, 12)

export function replayCircularRimCandidate(recipe: CircularRimRecipe): ReplayedRim {
  const { source, sourceBodyId, edgeIds, setback } = recipe
  const candidate = callGeometryRust<ReplayedRim>('brep_nurbs_circular_rim_replay_candidate', {
    source, sourceBodyId, edgeIds, setback,
  })
  if (candidate.status !== 'replayed-candidate' || candidate.sourceBodyId !== sourceBodyId ||
    candidate.edgeIds.length !== edgeIds.length || !candidate.edgeIds.every(id => edgeIds.includes(id)))
    throw Error('The circular rim recipe did not reproduce the selected source edges.')
  return candidate
}

function replay(body: DirectBody, recipe: DirectExactCircularRim): ReplayedRim {
  const candidate = replayCircularRimCandidate(recipe)
  if (!sameMeshJson(displayMesh(candidate.display), body.mesh))
    throw Error('The saved circular rim and its display mesh disagree.')
  return candidate
}

export function applyQualifiedCircularRim(
  body: DirectBody,
  result: Extract<CircularRimApplication, { status: 'proven' }>,
  setback: number,
): DirectBody {
  const { brep: source, ...rest } = body
  if (!source || body.instance || source.topologyIds?.bodies[0] !== result.sourceBodyId)
    throw Error('The circular rim result belongs to another source body.')
  return {
    ...rest,
    mesh: displayMesh(result.display),
    exactCircularRim: {
      format: 'exact-circular-rim/1',
      source,
      sourceBodyId: result.sourceBodyId,
      edgeIds: result.edgeIds,
      setback,
    },
  }
}

export function restoreSolidCircularRimBodies(document: DirectDocument): DirectDocument {
  for (const body of document.bodies) {
    if (body.exactCircularRim) replay(body, body.exactCircularRim)
  }
  return document
}

export function currentCircularRimBrep(body: DirectBody): NurbsBrep | undefined {
  if (!body.exactCircularRim) return undefined
  return replay(body, body.exactCircularRim).model
}


export async function prepareSolidCircularRim(
  body: DirectBody, edges: number[], setback: number, options: CircularRimWallOptions,
  checkpoint: KernelJobCheckpoint,
) {
  const source = body.brep
  const sourceBodyIdentity = source?.topologyIds?.bodies[0]
  if (!source || !sourceBodyIdentity || body.instance) throw Error('Select an independent B-rep body.')
  const edgeIds = edges.map(edge => source.topologyIds?.edges[edge])
  if (!edgeIds.every((id): id is string => typeof id === 'string'))
    throw Error('Select existing circular rim edges.')
  const result = await qualifyCircularRimApplication({ source, sourceBodyId: sourceBodyIdentity, edgeIds, setback }, options, checkpoint)
  return {
    id: body.id,
    sourceBodyIdentity,
    evidence: result.evidence,
    body: result.status === 'proven' ? applyQualifiedCircularRim(body, result, setback) : null,
  }
}
