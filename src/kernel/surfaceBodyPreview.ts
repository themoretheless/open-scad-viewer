import { meshEdgeLines } from './geometry/brep/edgeChords'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep/core'
import { thickenSurface, type ThickenedSurface } from './geometry/brep/miterShell'
import type { PolygonMesh } from './geometry/polygon'
import { sampleNurbsCurve } from './nurbsCurve'
import type { NurbsSurface } from './nurbsSurface'
import type { GraphRequest, GraphSnapshot } from './retainedCad'

export type SurfaceBodyRequest =
  GraphRequest | { action: 'thicken'; surface: NurbsSurface; thicknessMm: number; normalToleranceMm: number }

export type SurfaceBodySource = { type: 'graph'; snapshot: GraphSnapshot } | { type: 'patch'; skin: ThickenedSurface }
export type SurfaceBodyWire = [number, number, number][][]
export type SurfaceBodyPreview = SurfaceBodySource & { lines: SurfaceBodyWire; mesh: PolygonMesh | null }

/** Keep the B-rep authoritative. The polylines and mesh are disposable view data. */
function display(model: NurbsBrep | null): Pick<SurfaceBodyPreview, 'lines' | 'mesh'> {
  if (!model?.bodies.length) return { lines: [], mesh: null }
  const { mesh, lines } = solidFeatureDisplay(model, 8)
  return { lines, mesh: { positions: mesh.positions, indices: mesh.indices } }
}

/** Preserve face ownership on the triangle display for direct selection. */
export function solidFeatureDisplay(model: NurbsBrep, segments: number, edgeToleranceMm?: number) {
  const mesh = tessellateNurbsBrep(model, segments, edgeToleranceMm)
  const { positions, indices, report } = mesh
  if (!report.closed || !(report.signedVolumeMm3 > 0) || !indices.length || !positions.length)
    throw Error('The solid could not be tessellated as a closed display mesh.')
  if (model.edges.length > 8192) throw Error('The preview exceeds 8192 edges.')
  if (edgeToleranceMm !== undefined) return { mesh, lines: meshEdgeLines(model, mesh, edgeToleranceMm) }
  const lines = model.edges
    .filter(e => !e.degenerate)
    .map(
      e =>
        sampleNurbsCurve(e.curve, e.curve.degree === 1 && e.curve.controlPoints.length === 2 ? 2 : 24) as [
          number,
          number,
          number,
        ][],
    )
  return { lines, mesh }
}

/** Each call rebuilds the exact model in a warm worker, even on snapshot import. */
export function buildSurfaceBody(
  request: SurfaceBodyRequest,
  graph: (request: GraphRequest) => GraphSnapshot,
): SurfaceBodyPreview {
  if (request.action === 'thicken') {
    const skin = thickenSurface(request.surface, request.thicknessMm, {
      normalToleranceMm: request.normalToleranceMm,
      requireSolid: true,
    })
    if (
      skin.model &&
      (!skin.solidGeometryCertified || skin.volumeEmbedding?.orientation !== Math.sign(request.thicknessMm))
    )
      throw Error('Missing signed embedding proof.')
    return { type: 'patch', skin, ...display(skin.model) }
  }
  const snapshot = graph(request)
  return { type: 'graph', snapshot, ...display(snapshot.model) }
}
