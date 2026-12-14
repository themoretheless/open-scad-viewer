import { identityGroupPlacement, moveGroupFrame } from './directGroupPlacement'
import { worldPoints } from './directSketchGeometry'
import { validateBrepProfile } from '../kernel/geometry/brepProfile'
import { withRetainedProfile } from './retainedSketchProfile'
import { normalizePolygonMesh, type PolygonMesh } from '../kernel/geometry/polygon'
import type { DirectBody } from './directModeling'
import type { Vec3, SketchPlane } from './directSketchGeometry'
import { callGeometryRust } from '../kernel/geometry/kernel'
import { expectIndependentGeometry, requireHistoryPlacement } from './directHistoryGuards'
export interface SolidFace {
  triangles: number[]
  normal: Vec3
  offset: number
  vertices: number[]
  center: Vec3
}
export interface SolidEdge {
  a: number
  b: number
  faces: [number, number]
}
export type DirectSolidCapabilityCode =
  'BREP_ANALYTIC_CHAMFER_REFUSED' | 'BREP_ANALYTIC_FILLET_REFUSED' | 'BREP_ANALYTIC_SHELL_REFUSED'
export class DirectSolidCapabilityError extends Error {
  constructor(
    readonly code: DirectSolidCapabilityCode,
    message: string,
  ) {
    super(message)
    this.name = 'DirectSolidCapabilityError'
  }
}
/** Kernel results decode mesh fields as plain arrays; box them once, here. */
const typedBody = <T extends DirectBody>(body: T): T => {
  normalizePolygonMesh(body.mesh)
  return body
}
function requireIndependentBodies(bodies: readonly DirectBody[], placement = false) {
  const instance = bodies.find(body => body.instance)
  if (instance) throw Error('Edit the source or detach the instance: ' + instance.name)
  if (placement) requireHistoryPlacement(bodies)
  else bodies.forEach(expectIndependentGeometry)
}
export function solidTopology(mesh: PolygonMesh): { faces: SolidFace[]; edges: SolidEdge[] } {
  return callGeometryRust('cad_mesh_topology', { mesh })
}
/** Numerical unique-support admission for legacy display selections. */
export function selectedBrepSupport(body: DirectBody, triangles: number[]): number {
  return callGeometryRust<number>('cad_select_brep_support', { body, triangles })
}
export function selectedBrepStraightEdge(body: DirectBody, vertices: [number, number]): number {
  return callGeometryRust<number>('cad_select_brep_edge', { body, vertices })
}
export function facePlane(body: DirectBody, face: SolidFace): SketchPlane {
  const plane = callGeometryRust<SketchPlane>('cad_face_plane', { mesh: body.mesh, face })
  if (body.brep) {
    const support = selectedBrepSupport(body, face.triangles),
      surface = body.brep.faces[support]!.surface
    const [n0, n1, n2] = face.normal,
      [o0, o1, o2] = plane.origin,
      tolerance = Math.max(body.brep.toleranceMm * 10, 1e-6)
    for (const row of surface.controlPoints)
      for (const p of row) {
        if (Math.abs((p[0]! - o0) * n0 + (p[1]! - o1) * n1 + (p[2]! - o2) * n2) > tolerance)
          throw Error('Choose a planar face for a sketch.')
      }
  }
  return plane
}
export function pushPullFace(body: DirectBody, faceIndex: number, distance: number): DirectBody {
  requireIndependentBodies([body])
  return typedBody(callGeometryRust('cad_planar_edit', { body, action: 'push', faces: [faceIndex], amount: distance }))
}
/** Mesh edge authoring remains available only when no retained B-rep is present. */
export function bevelBrepBody(
  body: DirectBody,
  edges: number[],
  size: number,
  kind: 'chamfer' | 'fillet',
  segments = 16,
): DirectBody {
  requireIndependentBodies([body])
  if (body.brep) {
    throw new DirectSolidCapabilityError(
      kind === 'chamfer' ? 'BREP_ANALYTIC_CHAMFER_REFUSED' : 'BREP_ANALYTIC_FILLET_REFUSED',
      `Mesh ${kind} cannot be claimed as analytic-${kind} for B-rep bodies; refuse faceted fallback (openscad-viewer/brep-1 quarantine)`,
    )
  }
  return typedBody(callGeometryRust('cad_edge_edit', { body, edges, size, kind, segments }))
}
export function bevelSolidEdge(
  body: DirectBody,
  edgeIndex: number,
  size: number,
  kind: 'chamfer' | 'fillet',
): DirectBody {
  return bevelBrepBody(body, [edgeIndex], size, kind)
}
export function shellSolid(body: DirectBody, openingFaces: number[], thickness: number): DirectBody {
  requireIndependentBodies([body])
  if (body.brep) {
    throw new DirectSolidCapabilityError(
      'BREP_ANALYTIC_SHELL_REFUSED',
      'Mesh shell cannot be claimed as analytic-shell for B-rep bodies; refuse faceted fallback (openscad-viewer/brep-1 quarantine)',
    )
  }
  return typedBody(
    callGeometryRust('cad_planar_edit', { body, action: 'shell', faces: openingFaces, amount: thickness }),
  )
}
export function splitSolid(body: DirectBody, normal: Vec3, offset: number): [DirectBody, DirectBody] {
  requireIndependentBodies([body])
  const [positive, negative] = callGeometryRust<[DirectBody, DirectBody]>('cad_split_body', {
    body,
    normal,
    offset,
  }).map(typedBody) as [DirectBody, DirectBody]
  return [
    { ...positive, name: (body.name + ' · +').slice(0, 100) },
    { ...negative, id: body.id + '-split', name: (body.name + ' · −').slice(0, 100) },
  ]
}
export function transformBodies(
  bodies: DirectBody[],
  delta: Vec3,
  axis: Vec3,
  angle: number,
  scale: number,
): DirectBody[] {
  requireIndependentBodies(bodies, true)
  return callGeometryRust<DirectBody[]>('cad_transform_bodies', { bodies, delta, axis, angle, scale }).map(typedBody)
}

/** Transform the entire selection around one world-space pivot, preserving analytic sketches. */
export function transformSelection(
  document: import('./directModeling').DirectDocument,
  ids: string[],
  delta: Vec3,
  axis: Vec3,
  angle: number,
  scale: number,
  group?: string,
): import('./directModeling').DirectDocument {
  const selected = new Set(ids)
  const source = {
    version: document.version,
    bodies: document.bodies.filter(body => selected.has(body.id)),
    sketches: document.sketches
      .filter(sketch => selected.has(sketch.id))
      .map(sketch =>
        sketch.retainedProfile
          ? {
              ...sketch,
              points: sketch.retainedProfile.loops.flatMap(loop => loop.flatMap(curve => curve.controlPoints)) as [
                number,
                number,
              ][],
            }
          : sketch,
      ),
  }
  const idSet = selected
  requireHistoryPlacement(source.bodies)
  const result = callGeometryRust<import('./directModeling').DirectDocument>('cad_transform_selection', {
    document: source,
    ids,
    delta,
    axis,
    angle,
    scale,
  })
  for (const sketch of result.sketches)
    if (idSet.has(sketch.id) && sketch.retainedProfile) {
      let offset = 0
      for (const loop of sketch.retainedProfile.loops)
        for (const curve of loop) {
          const count = curve.controlPoints.length
          curve.controlPoints = sketch.points.slice(offset, offset + count)
          offset += count
        }
      Object.assign(
        sketch,
        withRetainedProfile(
          sketch,
          validateBrepProfile(sketch.retainedProfile.loops, 'material-left', sketch.retainedProfile.toleranceMm),
        ),
      )
    }
  result.bodies.forEach(typedBody)
  // Keep an independent result without encoding unchanged scene geometry through WASM.
  const next = structuredClone(document),
    bodies = new Map(result.bodies.map(body => [body.id, body])),
    sketches = new Map(result.sketches.map(sketch => [sketch.id, sketch]))
  next.bodies = next.bodies.map(body => bodies.get(body.id) ?? body)
  next.sketches = next.sketches.map(sketch => sketches.get(sketch.id) ?? sketch)
  if (group !== undefined) {
    const bounds = selectionBounds(source)
    const edit = callGeometryRust<number[][]>('cad_instance_transform', {
      mesh: { positions: bounds, indices: [] },
      matrix: identityGroupPlacement(),
      delta,
      axis,
      angle,
      scale,
    })
    next.groups = moveGroupFrame(document.groups ?? [], group, edit)
  }
  return next
}

/** Send only the two extremal points for the same native pivot used by the selection transform. */
function selectionBounds(source: Pick<import('./directModeling').DirectDocument, 'bodies' | 'sketches'>): number[] {
  const min = [Infinity, Infinity, Infinity],
    max = [-Infinity, -Infinity, -Infinity]
  const include = (points: ArrayLike<number>) => {
    for (let i = 0; i < points.length; i++) {
      const axis = i % 3,
        value = points[i]!
      min[axis] = Math.min(min[axis]!, value)
      max[axis] = Math.max(max[axis]!, value)
    }
  }
  for (const body of source.bodies) include(body.mesh.positions)
  for (const sketch of source.sketches) for (const point of worldPoints(sketch.points, sketch.plane)) include(point)
  if (!min.every(Number.isFinite)) throw Error('Group has no transformable geometry.')
  return [...min, ...max]
}
