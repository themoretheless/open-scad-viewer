import type { NurbsBrep } from './geometry/brep'
import type { FaceContactLimits, UV } from './solidFaceContactTypes'

export function faceContactExpectation(model: NurbsBrep, toleranceUv: number, limits: FaceContactLimits) {
  return {
    toleranceUv,
    limits: { ...limits },
    domains: model.faces.map(f => ({
      carrierKey: JSON.stringify(f.surface),
      uv: [
        [f.surface.knotsU[f.surface.degreeU], f.surface.knotsU[f.surface.controlPoints.length]],
        [f.surface.knotsV[f.surface.degreeV], f.surface.knotsV[f.surface.controlPoints[0]!.length]],
      ] as UV,
      edges: [...new Set([f.outer, ...f.holes].flatMap(l => model.loops[l]!.coedges.map(c => c.edge)))],
      vertices: [
        ...new Set(
          [f.outer, ...f.holes].flatMap(l => model.loops[l]!.coedges.flatMap(c => model.edges[c.edge]!.vertices)),
        ),
      ],
      periodic: !!(f.surface.periodicU || f.surface.periodicV),
    })),
  }
}
