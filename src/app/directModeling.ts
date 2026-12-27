import { callGeometryRust } from '../kernel/geometry/kernel'
import type { NurbsBrep } from '../kernel/geometry/brep'
import { extrudePolygonProfile } from '../kernel/geometry/polygon'
import { isCoordinate } from './directDocument/coordinates'
import type { DirectBody, DirectSketch } from './directDocument/model'
import { extrudeSketchProfile } from './directExtrusion'

export { MAX_DOCUMENT_CHARACTERS } from '../core/directDocumentLimits'
export { DirectHistory } from './directDocument/history'
export * from './directDocument/model'
export { MAX_DIRECT_INSTANCES, parseDirectDocument, parseDirectDocumentAsync } from './directDocument/parsing'
export { MAX_DRAFT_CHARACTERS, serializeDirectDocument, serializeDirectDraft } from './directDocument/serialization'

export function extrudeDirectSketch(sketch: DirectSketch, height: number, id: string): DirectBody {
  if (sketch.retainedProfile) throw Error('Use the exact profile extrusion for retained curves.')
  if (!sketch.closed || sketch.points.length < 3) throw new Error('Close the contour before extrusion.')
  if (!isCoordinate(height) || height <= 0) throw new Error('Height must be positive.')
  const { positions, indices } = extrudePolygonProfile({ outer: sketch.points }, [0, 0, height], sketch.plane)
  return { id, name: sketch.name + ' · 3D', mesh: { positions, indices } }
}

/** Author the sketch extrusion before deriving a display mesh. */
export const extrudeSketchBrep = (sketch: DirectSketch, height: number, baseZ = 0): NurbsBrep =>
  sketch.retainedProfile
    ? extrudeSketchProfile([sketch], height, baseZ)
    : callGeometryRust('brep_nurbs_sketch_extrude', { sketch, height, baseZ })

export function transformDirectPoints(points: number[][], delta: number[], angle: number, scale: number): number[][] {
  return callGeometryRust('cad_transform_points', { points, delta, angle, scale })
}

export { bodyPoints, directBodiesScad } from './directBodiesScad'
