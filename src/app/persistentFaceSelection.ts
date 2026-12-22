import type { DirectBody, DirectDocument } from './directModeling'
import type { DirectStep } from '../kernel/geometry/brep/directEdit'

export interface PersistentFaceRef {
  readonly bodyId: string
  readonly occurrencePath: readonly string[]
  readonly faceId: string
}

export type FaceLineageEvent =
  | { readonly kind: 'split'; readonly parentId: string; readonly childIds: readonly [string, string] }
  | { readonly kind: 'merge'; readonly sourceIds: readonly string[]; readonly targetId: string }

export type FaceSelectionResolution =
  | {
      readonly status: 'resolved'
      readonly bodyId: string
      readonly occurrencePath: readonly string[]
      readonly faceIndex: number
      readonly faceId: string
      readonly via: 'exact' | 'merged'
    }
  | {
      readonly status: 'ambiguous'
      readonly bodyId: string
      readonly occurrencePath: readonly string[]
      readonly parentFaceId: string
      readonly candidates: readonly { readonly faceIndex: number; readonly faceId: string }[]
      readonly reason: 'split-descendants'
    }
  | {
      readonly status: 'missing'
      readonly bodyId: string
      readonly occurrencePath: readonly string[]
      readonly faceId: string
      readonly reason: 'body-missing' | 'no-topology' | 'face-deleted'
    }

/** Occurrence path keeps shared-definition source and instance ID distinct. */
export function bodyOccurrencePath(body: { id: string; instance?: { sourceId: string } }): readonly string[] {
  return body.instance ? [body.instance.sourceId, body.id] : [body.id]
}

function samePath(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((part, i) => part === b[i])
}

/** Capture a persistent B-rep face reference bound to one exact body occurrence. */
export function captureFaceSelection(document: DirectDocument, bodyId: string, faceIndex: number): PersistentFaceRef {
  const body = document.bodies.find(item => item.id === bodyId)
  if (!body) throw Error(`Body not found: ${bodyId}`)
  const faces = body.brep?.topologyIds?.faces
  if (!faces || !Number.isInteger(faceIndex) || faceIndex < 0 || faceIndex >= faces.length) {
    throw Error(`Face index ${faceIndex} has no persistent topology ID on body ${bodyId}.`)
  }
  const faceId = faces[faceIndex]!
  return { bodyId: body.id, occurrencePath: bodyOccurrencePath(body), faceId }
}

/** Extract split and merge lineage records from active direct-edit history steps. */
export function extractLineageFromSteps(steps: readonly DirectStep[]): FaceLineageEvent[] {
  const events: FaceLineageEvent[] = []
  const splitByEdge = new Map<string, readonly [string, string]>()
  for (const step of steps) {
    if (step.suppressed || step.dangling || !step.report) continue
    const { edit, report } = step
    if (edit.kind === 'split-face' && typeof edit.face === 'string' && report.childIds?.length === 2) {
      events.push({ kind: 'split', parentId: edit.face, childIds: report.childIds })
      if (typeof report.edgeId === 'string') splitByEdge.set(report.edgeId, report.childIds)
      continue
    }
    if (edit.kind === 'join-faces') {
      const targetId = report.faceId
      const pairedByEdge = typeof edit.edge === 'string' ? splitByEdge.get(edit.edge) : undefined
      const sourceIds =
        report.removedFaceIds && report.removedFaceIds.length > 0
          ? targetId
            ? [targetId, ...report.removedFaceIds]
            : [...report.removedFaceIds]
          : report.mergedFaceIds && report.mergedFaceIds.length > 0
            ? [...report.mergedFaceIds]
            : pairedByEdge
              ? [...pairedByEdge]
              : []
      if (targetId && sourceIds.length > 0) {
        events.push({ kind: 'merge', sourceIds: [...new Set(sourceIds)], targetId })
      }
      continue
    }
    if (edit.kind === 'merge-grid' && report.faceId && report.mergedFaceIds?.length) {
      events.push({ kind: 'merge', sourceIds: [...report.mergedFaceIds], targetId: report.faceId })
    }
  }
  return events
}

/**
 * Resolve a captured face reference against one body and lineage.
 * Survives arbitrary face renumbering, refuses ambiguous split descendants
 * instead of guessing, and rejoins cleanly after a subsequent merge.
 */
export function resolveFaceOnBody(
  body: DirectBody | undefined,
  ref: PersistentFaceRef,
  lineage: readonly FaceLineageEvent[] = [],
): FaceSelectionResolution {
  if (!body || body.id !== ref.bodyId || !samePath(bodyOccurrencePath(body), ref.occurrencePath)) {
    return {
      status: 'missing',
      bodyId: ref.bodyId,
      occurrencePath: ref.occurrencePath,
      faceId: ref.faceId,
      reason: 'body-missing',
    }
  }
  const faces = body.brep?.topologyIds?.faces
  if (!faces) {
    return {
      status: 'missing',
      bodyId: ref.bodyId,
      occurrencePath: ref.occurrencePath,
      faceId: ref.faceId,
      reason: 'no-topology',
    }
  }
  const indexById = new Map<string, number>()
  for (let i = 0; i < faces.length; i++) indexById.set(faces[i]!, i)

  const exactIndex = indexById.get(ref.faceId)
  if (exactIndex !== undefined) {
    return {
      status: 'resolved',
      bodyId: body.id,
      occurrencePath: ref.occurrencePath,
      faceIndex: exactIndex,
      faceId: ref.faceId,
      via: 'exact',
    }
  }

  const active = new Set<string>([ref.faceId])
  for (const event of lineage) {
    if (event.kind === 'split') {
      if (active.delete(event.parentId)) {
        active.add(event.childIds[0])
        active.add(event.childIds[1])
      }
    } else if (event.sourceIds.some(id => active.has(id))) {
      for (const id of event.sourceIds) active.delete(id)
      active.add(event.targetId)
    }
  }

  const candidates: { faceIndex: number; faceId: string }[] = []
  for (const id of active) {
    const idx = indexById.get(id)
    if (idx !== undefined) candidates.push({ faceIndex: idx, faceId: id })
  }
  candidates.sort((a, b) => a.faceIndex - b.faceIndex)

  if (candidates.length === 1) {
    const only = candidates[0]!
    return {
      status: 'resolved',
      bodyId: body.id,
      occurrencePath: ref.occurrencePath,
      faceIndex: only.faceIndex,
      faceId: only.faceId,
      via: 'merged',
    }
  }
  if (candidates.length > 1) {
    return {
      status: 'ambiguous',
      bodyId: body.id,
      occurrencePath: ref.occurrencePath,
      parentFaceId: ref.faceId,
      candidates,
      reason: 'split-descendants',
    }
  }
  return {
    status: 'missing',
    bodyId: ref.bodyId,
    occurrencePath: ref.occurrencePath,
    faceId: ref.faceId,
    reason: 'face-deleted',
  }
}

/**
 * Resolve a captured face reference against the current document and lineage.
 * Survives arbitrary face renumbering, refuses ambiguous split descendants
 * instead of guessing, and rejoins cleanly after a subsequent merge.
 */
export function resolveFaceSelection(
  document: DirectDocument,
  ref: PersistentFaceRef,
  lineage: readonly FaceLineageEvent[] = [],
): FaceSelectionResolution {
  return resolveFaceOnBody(
    document.bodies.find(item => item.id === ref.bodyId),
    ref,
    lineage,
  )
}

/** Fail closed unless selection resolves to exactly one live face on the intended occurrence. */
export function guardSelectionForEdit(resolution: FaceSelectionResolution): {
  bodyId: string
  faceIndex: number
  faceId: string
} {
  if (resolution.status === 'resolved') {
    return { bodyId: resolution.bodyId, faceIndex: resolution.faceIndex, faceId: resolution.faceId }
  }
  if (resolution.status === 'ambiguous') {
    const ids = resolution.candidates.map(c => c.faceId).join(', ')
    throw Error(`Ambiguous face selection after split of ${resolution.parentFaceId}: choose one of ${ids}.`)
  }
  throw Error(`Face selection ${resolution.faceId} on body ${resolution.bodyId} is unavailable (${resolution.reason}).`)
}
