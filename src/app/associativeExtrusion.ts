import {
  applyDirectExtrusionProfile,
  brepFacePlane,
  directExtrusionTargets,
  extrudeHeightUpToBody,
  extrudeHeightUpToPlane,
  type DirectExtrusionOperation,
  type ExtrudeUpToSide,
} from './directExtrusion'
import type { DirectDocument, DirectSketch } from './directModeling'
import type { SketchPlane } from './directSketchGeometry'
import {
  captureFaceSelection,
  resolveFaceSelection,
  type FaceLineageEvent,
  type PersistentFaceRef,
} from './persistentFaceSelection'
import { projectBrepFaceToPlane, type ProjectedSketch } from './sketchProjection'

export interface SketchProjectionLink {
  readonly id: string
  readonly faceRef: PersistentFaceRef
  readonly targetPlane: SketchPlane
}

export type ProjectedSketchRebuildResult =
  | {
      readonly status: 'resolved'
      readonly faceId: string
      readonly faceIndex: number
      readonly sketches: ProjectedSketch[]
    }
  | {
      readonly status: 'broken'
      readonly reason: string
      readonly bodyId: string
      readonly faceId: string
    }

export type AssociativeExtrusionUpTo =
  | { readonly kind: 'distance'; readonly height: number }
  | { readonly kind: 'face'; readonly target: PersistentFaceRef }
  | { readonly kind: 'body'; readonly bodyId: string; readonly side: ExtrudeUpToSide }

export interface AssociativeExtrusionFeature {
  readonly id: string
  readonly operation: DirectExtrusionOperation
  readonly sketchIds: readonly string[]
  readonly projectionLink?: SketchProjectionLink
  readonly offset: number
  readonly upTo: AssociativeExtrusionUpTo
  readonly targetId: string
  readonly targetIds?: readonly string[]
  readonly segments?: number
}

export interface AssociativeRebuildHistoryEntry {
  readonly featureId: string
  readonly status: 'ok' | 'broken'
  readonly stage?: 'projection' | 'up-to-target' | 'boolean-target'
  readonly reason?: string
  readonly brokenRef?: PersistentFaceRef
  readonly heightMm?: number
  readonly operation: DirectExtrusionOperation
  readonly targetIds: readonly string[]
}

export type AssociativeExtrusionRebuildResult =
  | {
      readonly status: 'ok'
      readonly document: DirectDocument
      readonly heightMm: number
      readonly historyEntry: AssociativeRebuildHistoryEntry
    }
  | {
      readonly status: 'broken'
      readonly document: DirectDocument
      readonly historyEntry: AssociativeRebuildHistoryEntry
    }

/** Capture a persistent projection link from a planar B-rep face onto a target sketch plane. */
export function createSketchProjectionLink(
  document: DirectDocument,
  bodyId: string,
  faceIndex: number,
  targetPlane: SketchPlane,
  id = 'proj-1',
): SketchProjectionLink {
  const body = document.bodies.find(item => item.id === bodyId)
  if (!body?.brep) throw Error(`B-rep body not found: ${bodyId}`)
  const faceRef = captureFaceSelection(document, bodyId, faceIndex)
  projectBrepFaceToPlane(body.brep, faceIndex, targetPlane)
  return {
    id,
    faceRef,
    targetPlane: {
      origin: [...targetPlane.origin],
      u: [...targetPlane.u],
      v: [...targetPlane.v],
    },
  }
}

/** Rebuild a projected sketch link against current geometry and lineage, reporting broken links explicitly. */
export function rebuildProjectedSketches(
  document: DirectDocument,
  link: SketchProjectionLink,
  lineage: readonly FaceLineageEvent[] = [],
): ProjectedSketchRebuildResult {
  const resolution = resolveFaceSelection(document, link.faceRef, lineage)
  if (resolution.status !== 'resolved') {
    return {
      status: 'broken',
      reason: resolution.reason,
      bodyId: link.faceRef.bodyId,
      faceId: link.faceRef.faceId,
    }
  }
  const body = document.bodies.find(item => item.id === resolution.bodyId)
  if (!body?.brep) {
    return {
      status: 'broken',
      reason: 'body-missing',
      bodyId: link.faceRef.bodyId,
      faceId: link.faceRef.faceId,
    }
  }
  try {
    const sketches = projectBrepFaceToPlane(body.brep, resolution.faceIndex, link.targetPlane)
    return { status: 'resolved', faceId: resolution.faceId, faceIndex: resolution.faceIndex, sketches }
  } catch (error) {
    return {
      status: 'broken',
      reason: error instanceof Error ? error.message : String(error),
      bodyId: link.faceRef.bodyId,
      faceId: link.faceRef.faceId,
    }
  }
}

/**
 * Rebuild an associative extrusion (optional projection link, up-to distance/face/body,
 * and separate new-body vs Boolean target mode). Broken references leave `document`
 * unchanged and record the exact broken link and stage in `historyEntry`.
 */
export function rebuildAssociativeExtrusion(
  document: DirectDocument,
  feature: AssociativeExtrusionFeature,
  lineage: readonly FaceLineageEvent[] = [],
): AssociativeExtrusionRebuildResult {
  const targetIds = directExtrusionTargets({
    operation: feature.operation,
    targetId: feature.targetId,
    ...(feature.targetIds ? { targetIds: [...feature.targetIds] } : {}),
  })
  const broken = (
    stage: 'projection' | 'up-to-target' | 'boolean-target',
    reason: string,
    brokenRef?: PersistentFaceRef,
  ): AssociativeExtrusionRebuildResult => ({
    status: 'broken',
    document,
    historyEntry: {
      featureId: feature.id,
      status: 'broken',
      stage,
      reason,
      ...(brokenRef ? { brokenRef } : {}),
      operation: feature.operation,
      targetIds,
    },
  })

  let workingDoc: DirectDocument = document
  if (feature.projectionLink) {
    const proj = rebuildProjectedSketches(workingDoc, feature.projectionLink, lineage)
    if (proj.status === 'broken') return broken('projection', proj.reason, feature.projectionLink.faceRef)
    const updatedSketches: DirectSketch[] = workingDoc.sketches.map(sketch => {
      const idx = feature.sketchIds.indexOf(sketch.id)
      const projected = idx >= 0 ? proj.sketches[idx] : undefined
      if (!projected) return sketch
      return {
        ...sketch,
        points: projected.points,
        closed: projected.closed,
        plane: projected.plane,
        ...(projected.analytic ? { analytic: projected.analytic } : {}),
      }
    })
    workingDoc = { ...workingDoc, sketches: updatedSketches }
  }

  const primarySketch = workingDoc.sketches.find(s => s.id === feature.sketchIds[0])
  if (!primarySketch) return broken('projection', 'profile-missing')

  let heightMm: number
  if (feature.upTo.kind === 'distance') {
    heightMm = feature.upTo.height
  } else if (feature.upTo.kind === 'face') {
    const resolution = resolveFaceSelection(workingDoc, feature.upTo.target, lineage)
    if (resolution.status !== 'resolved') return broken('up-to-target', resolution.reason, feature.upTo.target)
    const body = workingDoc.bodies.find(item => item.id === resolution.bodyId)
    const face = body?.brep?.faces[resolution.faceIndex]
    if (!body?.brep || !face) return broken('up-to-target', 'face-deleted', feature.upTo.target)
    const plane = brepFacePlane(face.surface.controlPoints, Math.max(body.brep.toleranceMm * 10, 1e-6))
    if (!plane) return broken('up-to-target', 'not-planar', feature.upTo.target)
    heightMm = extrudeHeightUpToPlane(primarySketch.plane, feature.offset, plane)
  } else {
    const targetBodyId = feature.upTo.bodyId
    const targetBody = workingDoc.bodies.find(item => item.id === targetBodyId)
    if (!targetBody) return broken('up-to-target', 'body-missing')
    heightMm = extrudeHeightUpToBody(primarySketch.plane, feature.offset, targetBody, feature.upTo.side)
  }

  if (feature.operation !== 'new') {
    for (const id of targetIds) {
      if (!workingDoc.bodies.some(item => item.id === id)) return broken('boolean-target', 'body-missing')
    }
  }

  const nextDoc = applyDirectExtrusionProfile(workingDoc, {
    sketchIds: [...feature.sketchIds],
    height: heightMm,
    offset: feature.offset,
    operation: feature.operation,
    targetId: feature.targetId,
    ...(feature.targetIds ? { targetIds: [...feature.targetIds] } : {}),
    id: feature.id,
    ...(feature.segments !== undefined ? { segments: feature.segments } : {}),
  })
  return {
    status: 'ok',
    document: nextDoc,
    heightMm,
    historyEntry: {
      featureId: feature.id,
      status: 'ok',
      heightMm,
      operation: feature.operation,
      targetIds,
    },
  }
}
