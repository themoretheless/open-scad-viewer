import type { TopoId } from '../../../core/topologyLineage'
import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'

export interface SampledBrepLoop {
  face: number
  faceId: TopoId
  loopIndex: number
  loopId: TopoId
  hole: boolean
  segments: number
  sampledOnly: true
  maxSampleGapMm: number
  uses: {
    edge: number
    edgeId: TopoId
    reversed: boolean
    degenerate: boolean
    uv: [number, number][]
    edgePointsMm: [number, number, number][]
    liftedPointsMm: [number, number, number][]
  }[]
}

/** Samples both incident curves in face order, including their endpoints. */
export const sampleBrepLoop = (model: NurbsBrep, face: number, loopIndex?: number, segments = 8): SampledBrepLoop =>
  callGeometryRust('brep_sample_loop', { model, face, loopIndex, segments })
