import { extrusionDistance } from '../forma/paletteKernel.mjs'
import { sketchProfile } from './retainedSketchProfile'
import { DirectInputError } from '../i18n/kernelErrors'
import {
  extrudeSketchBrep,
  parseDirectDocument,
  type DirectBody,
  type DirectDocument,
  type DirectSketch,
} from './directModeling'
import { bodyOccurrencePath, type PersistentFaceRef } from './persistentFaceSelection'
import { cross3, xyPlane, type SketchPlane } from './directSketchGeometry'
import {
  booleanNurbsBrep,
  extrudeBrepCurves,
  tessellateNurbsBrep,
  transformNurbsBrep,
  wrapBrepProfile,
  type NurbsBrep,
} from '../kernel/geometry/brep'
import { authorBrepProfile, transformBrepProfile, validateBrepProfile } from '../kernel/geometry/brepProfile'
import { booleanPolygonMeshes } from '../kernel/geometry/polygon'
import { stringifyMeshJson } from '../exchange/meshJson'
import { bodyReach } from './bodyReach'
import { extrudeUpToSurface, surfaceReach } from './extrudeUpToSurface'

export function sameSketchPlane(a: SketchPlane = xyPlane(), b: SketchPlane = xyPlane()) {
  const ao = a.origin,
    au = a.u,
    av = a.v
  const bo = b.origin,
    bu = b.u,
    bv = b.v
  return (
    Math.abs(ao[0] - bo[0]) < 1e-7 &&
    Math.abs(ao[1] - bo[1]) < 1e-7 &&
    Math.abs(ao[2] - bo[2]) < 1e-7 &&
    Math.abs(au[0] - bu[0]) < 1e-7 &&
    Math.abs(au[1] - bu[1]) < 1e-7 &&
    Math.abs(au[2] - bu[2]) < 1e-7 &&
    Math.abs(av[0] - bv[0]) < 1e-7 &&
    Math.abs(av[1] - bv[1]) < 1e-7 &&
    Math.abs(av[2] - bv[2]) < 1e-7
  )
}
/** True when two non-adjacent edges of a closed polygon cross or touch. */
export function polygonSelfIntersects(points: readonly (readonly number[])[]): boolean {
  const n = points.length
  if (n < 4) return false
  const eps = 1e-12
  const ax = new Float64Array(n),
    ay = new Float64Array(n),
    bx = new Float64Array(n),
    by = new Float64Array(n),
    minX = new Float64Array(n),
    maxX = new Float64Array(n),
    minY = new Float64Array(n),
    maxY = new Float64Array(n)
  for (let i = 0; i < n; i++) {
    const p = points[i]!,
      q = points[(i + 1) % n]!
    const px = p[0]!,
      py = p[1]!,
      qx = q[0]!,
      qy = q[1]!
    ax[i] = px
    ay[i] = py
    bx[i] = qx
    by[i] = qy
    minX[i] = px < qx ? px : qx
    maxX[i] = px > qx ? px : qx
    minY[i] = py < qy ? py : qy
    maxY[i] = py > qy ? py : qy
  }
  const orient = (px: number, py: number, qx: number, qy: number, rx: number, ry: number) =>
    (qx - px) * (ry - py) - (qy - py) * (rx - px)
  for (let i = 0; i < n; i++) {
    const axi = ax[i]!,
      ayi = ay[i]!,
      bxi = bx[i]!,
      byi = by[i]!,
      minXi = minX[i]!,
      maxXi = maxX[i]!,
      minYi = minY[i]!,
      maxYi = maxY[i]!
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue
      const minXj = minX[j]!,
        maxXj = maxX[j]!,
        minYj = minY[j]!,
        maxYj = maxY[j]!
      if (maxXi < minXj - eps || maxXj < minXi - eps || maxYi < minYj - eps || maxYj < minYi - eps) continue
      const cx = ax[j]!,
        cy = ay[j]!,
        dx = bx[j]!,
        dy = by[j]!
      const o1 = orient(axi, ayi, bxi, byi, cx, cy),
        o2 = orient(axi, ayi, bxi, byi, dx, dy),
        o3 = orient(cx, cy, dx, dy, axi, ayi),
        o4 = orient(cx, cy, dx, dy, bxi, byi)
      if (((o1 > eps && o2 < -eps) || (o1 < -eps && o2 > eps)) && ((o3 > eps && o4 < -eps) || (o3 < -eps && o4 > eps)))
        return true
      if (Math.abs(o1) <= eps && cx >= minXi - eps && cx <= maxXi + eps && cy >= minYi - eps && cy <= maxYi + eps)
        return true
      if (Math.abs(o2) <= eps && dx >= minXi - eps && dx <= maxXi + eps && dy >= minYi - eps && dy <= maxYi + eps)
        return true
      if (Math.abs(o3) <= eps && axi >= minXj - eps && axi <= maxXj + eps && ayi >= minYj - eps && ayi <= maxYj + eps)
        return true
      if (Math.abs(o4) <= eps && bxi >= minXj - eps && bxi <= maxXj + eps && byi >= minYj - eps && byi <= maxYj + eps)
        return true
    }
  }
  return false
}
/** Contours of one plane, checked together with the height; returns that plane. */
function checkedPlane(sketches: readonly DirectSketch[], height: number, offset: number): SketchPlane {
  if (!sketches.length || sketches.some(s => !s.closed))
    throw new DirectInputError(
      'DIRECT_PROFILE_MISSING',
      'Select at least one closed contour.',
      undefined,
      sketches.filter(s => !s.closed).map(s => s.id),
    )
  if (!Number.isFinite(height) || Math.abs(height) < 0.00001 || !Number.isFinite(offset))
    throw new DirectInputError('DIRECT_EXTRUDE_HEIGHT', 'Extrusion height must be finite and nonzero.', 'height')
  const plane = sketches[0]!.plane ?? xyPlane()
  if (sketches.some(s => !sameSketchPlane(s.plane, plane)))
    throw new DirectInputError(
      'DIRECT_PROFILE_PLANE',
      'All profile contours must lie on the same workplane.',
      undefined,
      sketches.filter(s => !sameSketchPlane(s.plane, plane)).map(s => s.id),
    )
  for (const sketch of sketches)
    if (!sketch.retainedProfile && !sketch.analytic && polygonSelfIntersects(sketch.points))
      throw new DirectInputError('DIRECT_SKETCH_SELF_INTERSECTION', 'Profile contour intersects itself.', undefined, [
        sketch.id,
      ])
  return plane
}
/** Nested contours use even/odd fill; circles remain rational curves. */
function sketchLoops(sketches: readonly DirectSketch[]) {
  const loops = sketches.flatMap(sketch => {
    if (sketch.retainedProfile) return sketchProfile(sketch).loops
    if (sketch.analytic?.kind === 'circle') {
      const { center, radius } = sketch.analytic
      return transformBrepProfile(authorBrepProfile({ kind: 'circle', radius }), [
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        center[0],
        center[1],
        0,
        1,
      ]).loops
    }
    return authorBrepProfile({ kind: 'polygon', rings: [sketch.points] }).loops
  })
  return validateBrepProfile(loops, 'even-odd').loops
}
export function extrudeSketchProfile(sketches: readonly DirectSketch[], height: number, offset = 0): NurbsBrep {
  const plane = checkedPlane(sketches, height, offset)
  if (sketches.length === 1 && !sketches[0]!.retainedProfile) return extrudeSketchBrep(sketches[0]!, height, offset)
  const solid = extrudeBrepCurves(sketchLoops(sketches), offset + Math.min(0, height), offset + Math.max(0, height))
  const n = cross3(plane.u, plane.v)
  return transformNurbsBrep(solid, [
    [plane.u[0], plane.v[0], n[0], plane.origin[0]],
    [plane.u[1], plane.v[1], n[1], plane.origin[1]],
    [plane.u[2], plane.v[2], n[2], plane.origin[2]],
    [0, 0, 0, 1],
  ])
}
/**
 * C30: the profile wrapped on the nearest parallel cylinder of a body. A new body goes outward for a positive height;
 * other operations change the wall of the body itself.
 */
function wrapSketchProfile(
  sketches: readonly DirectSketch[],
  height: number,
  body: DirectBody | undefined,
  operation: DirectExtrusionOperation,
): NurbsBrep {
  const { origin, u, v } = checkedPlane(sketches, height, 0)
  if (!body?.brep) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.')
  return wrapBrepProfile(
    body.brep,
    sketchLoops(sketches),
    [origin, u, v],
    height,
    operation === 'new' ? undefined : operation,
  ).brep
}
export type ExtrudeUpToSide = 'near' | 'far'
/**
 * C9 "build up to selected geometry": the signed extrusion height that brings the profile plane
 * (shifted by `offset` along its normal) to the near or far side of a body along the plane normal.
 * The mesh tells the side; an exact body then gives the height of its own surface (`bodyReach`).
 * A body that crosses the profile plane is reached at its extent on the normal side.
 */
export function extrudeHeightUpToBody(
  plane: SketchPlane | undefined,
  offset: number,
  body: Pick<DirectBody, 'id' | 'mesh' | 'brep'>,
  side: ExtrudeUpToSide,
): number {
  const { error, height } = extrusionDistance(plane ?? xyPlane(), offset, body.mesh.positions, side === 'far' ? 1 : 0)
  if (error === 1) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.', undefined, [body.id])
  if (error)
    throw new DirectInputError('DIRECT_EXTRUDE_HEIGHT', 'Extrusion height must be finite and nonzero.', 'height')
  return body.brep ? exactHeight(plane ?? xyPlane(), offset, body.brep, body.mesh.positions, height) : height
}
/** The height of the surface of a body at the side of it that its mesh reaches at `height`. */
function exactHeight(
  { origin, u, v }: SketchPlane,
  offset: number,
  brep: NurbsBrep,
  positions: ArrayLike<number>,
  height: number,
): number {
  const normal = cross3(u, v),
    length = Math.hypot(...normal),
    n = normal.map(x => x / length)
  const base = n.reduce((sum, x, k) => sum + x * origin[k]!, offset)
  let low = Infinity,
    high = -Infinity
  for (let i = 0; i + 2 < positions.length; i += 3) {
    const h = n[0]! * positions[i]! + n[1]! * positions[i + 1]! + n[2]! * positions[i + 2]! - base
    low = Math.min(low, h)
    high = Math.max(high, h)
  }
  if (Math.abs(high - height) <= Math.abs(low - height)) return bodyReach(brep, positions, n) - base
  const back = n.map(x => -x)
  return -bodyReach(brep, positions, back) - base
}
/** A target plane for C9 "extrude up to": a point on it and its normal (any length). */
export interface ExtrudeUpToPlane {
  origin: readonly number[]
  normal: readonly number[]
}
/**
 * C9 "build up to a selected face or plane": the signed height along the profile normal at which
 * the profile plane (shifted by `offset`) meets the target plane, measured at the profile origin.
 * Refuses (DIRECT_UP_TO_PLANE) a target parallel to the profile normal and one that coincides with
 * the shifted profile plane.
 */
export function extrudeHeightUpToPlane(
  plane: SketchPlane | undefined,
  offset: number,
  target: ExtrudeUpToPlane,
): number {
  const { error, height } = extrusionDistance(
    plane ?? xyPlane(),
    offset,
    [target.origin[0]!, target.origin[1]!, target.origin[2]!, target.normal[0]!, target.normal[1]!, target.normal[2]!],
    2,
  )
  if (error) {
    const reasons: Record<number, string> = {
      3: 'The up-to plane needs a nonzero normal.',
      4: 'The up-to plane runs parallel to the profile normal and is never reached.',
      6: 'The up-to plane coincides with the profile plane: the height would be zero.',
    }
    throw new DirectInputError('DIRECT_UP_TO_PLANE', reasons[error] ?? 'The up-to plane cannot be reached.')
  }
  return height
}
/** One planar face of a body that "extrude up to" can target. */
export interface PlanarFaceTarget extends ExtrudeUpToPlane {
  bodyId: string
  face: number
  faceId?: string
  binding?: PersistentFaceRef
}
/**
 * Planar faces of a body. A B-rep body lists its faces whose control net is flat (curved faces are
 * left out, never approximated by their tessellation); a mesh-only body lists coplanar triangle groups.
 */
export function planarFaceTargets(
  body: Pick<DirectBody, 'id' | 'mesh' | 'brep' | 'instance'>,
  limit = 64,
): PlanarFaceTarget[] {
  const out: PlanarFaceTarget[] = []
  if (body.brep) {
    const tol = Math.max(body.brep.toleranceMm * 10, 1e-6)
    const faceIds = body.brep.topologyIds?.faces
    body.brep.faces.forEach((face, i) => {
      if (out.length >= limit) return
      const plane = brepFacePlane(face.surface.controlPoints, tol)
      if (!plane) return
      const faceId = faceIds?.[i]
      const binding = faceId ? { bodyId: body.id, occurrencePath: bodyOccurrencePath(body), faceId } : undefined
      out.push({ bodyId: body.id, face: i, ...(faceId ? { faceId } : {}), ...(binding ? { binding } : {}), ...plane })
    })
    return out
  }
  const pos = body.mesh.positions,
    idx = body.mesh.indices,
    groups = new Map<string, PlanarFaceTarget>()
  for (let t = 0; t + 2 < idx.length && groups.size < limit; t += 3) {
    const i0 = idx[t]! * 3,
      i1 = idx[t + 1]! * 3,
      i2 = idx[t + 2]! * 3
    const ax = pos[i0]!,
      ay = pos[i0 + 1]!,
      az = pos[i0 + 2]!
    const abx = pos[i1]! - ax,
      aby = pos[i1 + 1]! - ay,
      abz = pos[i1 + 2]! - az
    const acx = pos[i2]! - ax,
      acy = pos[i2 + 1]! - ay,
      acz = pos[i2 + 2]! - az
    const nx = aby * acz - abz * acy,
      ny = abz * acx - abx * acz,
      nz = abx * acy - aby * acx
    const l = Math.hypot(nx, ny, nz)
    if (!(l > 1e-12)) continue
    const inv = 1 / l
    const ux = nx * inv,
      uy = ny * inv,
      uz = nz * inv
    const d = ux * ax + uy * ay + uz * az
    const key = `${Math.round(ux * 1e5)},${Math.round(uy * 1e5)},${Math.round(uz * 1e5)},${Math.round(d * 1e4)}`
    if (!groups.has(key))
      groups.set(key, { bodyId: body.id, face: groups.size, origin: [ax, ay, az], normal: [ux, uy, uz] })
  }
  return [...groups.values()]
}
/**
 * C9: the planar face target under a picked working-mesh triangle, or null when the triangle lies on a
 * curved face (its tangent plane is never offered in place of the face) or the index is out of range.
 */
export function planarFaceTargetAtTriangle(
  body: Pick<DirectBody, 'id' | 'mesh' | 'brep' | 'instance'>,
  triangle: number,
): PlanarFaceTarget | null {
  const pos = body.mesh.positions,
    idx = body.mesh.indices
  if (!Number.isInteger(triangle) || triangle < 0 || triangle * 3 + 2 >= idx.length) return null
  const meshFaceIds = (body.mesh as { topologyFaceIds?: readonly string[] }).topologyFaceIds
  const brepFaceIds = body.brep?.topologyIds?.faces
  if (body.brep && brepFaceIds && meshFaceIds && triangle < meshFaceIds.length) {
    const faceId = meshFaceIds[triangle]!
    const faceIdx = brepFaceIds.indexOf(faceId)
    if (faceIdx >= 0) {
      const tol = Math.max(body.brep.toleranceMm * 10, 1e-6)
      const plane = brepFacePlane(body.brep.faces[faceIdx]!.surface.controlPoints, tol)
      if (!plane) return null
      return {
        bodyId: body.id,
        face: faceIdx,
        faceId,
        binding: { bodyId: body.id, occurrencePath: bodyOccurrencePath(body), faceId },
        ...plane,
      }
    }
  }
  const pts = [0, 1, 2].map(k => {
    const v = idx[triangle * 3 + k]!
    return [pos[v * 3]!, pos[v * 3 + 1]!, pos[v * 3 + 2]!]
  })
  const n = cross3(
      [pts[1]![0]! - pts[0]![0]!, pts[1]![1]! - pts[0]![1]!, pts[1]![2]! - pts[0]![2]!],
      [pts[2]![0]! - pts[0]![0]!, pts[2]![1]! - pts[0]![1]!, pts[2]![2]! - pts[0]![2]!],
    ),
    l = Math.hypot(n[0], n[1], n[2])
  if (!(l > 1e-12)) return null
  const size = Math.max(1, ...pts.flat().map(Math.abs)),
    tol = Math.max((body.brep?.toleranceMm ?? 0) * 10, 1e-5 * size)
  for (const f of planarFaceTargets(body, Infinity)) {
    const fl = Math.hypot(f.normal[0]!, f.normal[1]!, f.normal[2]!)
    if (
      !(fl > 0) ||
      Math.abs(Math.abs(n[0] * f.normal[0]! + n[1] * f.normal[1]! + n[2] * f.normal[2]!) / (l * fl) - 1) > 1e-4
    )
      continue
    if (
      pts.every(
        p =>
          Math.abs(
            (p[0]! - f.origin[0]!) * f.normal[0]! +
              (p[1]! - f.origin[1]!) * f.normal[1]! +
              (p[2]! - f.origin[2]!) * f.normal[2]!,
          ) /
            fl <=
          tol,
      )
    )
      return f
  }
  return null
}
/** The plane through a flat control net, or null when the net is curved. */
export function brepFacePlane(
  controlPoints: readonly (readonly (readonly number[])[])[],
  tolerance = 1e-6,
): ExtrudeUpToPlane | null {
  const pts = controlPoints.flat()
  if (pts.length < 3) return null
  const a = pts[0]!
  let normal: number[] | null = null
  for (let i = 1; i < pts.length && !normal; i++)
    for (let j = i + 1; j < pts.length; j++) {
      const nn = cross3(
          [pts[i]![0]! - a[0]!, pts[i]![1]! - a[1]!, pts[i]![2]! - a[2]!],
          [pts[j]![0]! - a[0]!, pts[j]![1]! - a[1]!, pts[j]![2]! - a[2]!],
        ),
        l = Math.hypot(nn[0], nn[1], nn[2])
      if (l > 1e-9) {
        normal = nn.map(x => x / l)
        break
      }
    }
  if (!normal) return null
  for (const q of pts)
    if (
      Math.abs((q[0]! - a[0]!) * normal[0]! + (q[1]! - a[1]!) * normal[1]! + (q[2]! - a[2]!) * normal[2]!) > tolerance
    )
      return null
  return { origin: [a[0]!, a[1]!, a[2]!], normal }
}
export type DirectExtrusionOperation = 'new' | 'union' | 'difference' | 'intersection'
/**
 * `targetIds` lists further bodies the same tool combines with in one command, after `targetId`,
 * so one cutter can subtract from several parts. Each target is combined independently.
 */
export interface DirectExtrusionOptions {
  sketchIds: string[]
  height: number
  offset: number
  operation: DirectExtrusionOperation
  targetId: string
  targetIds?: string[]
  /** Body with a cylinder to wrap the profile on. An operation on a body wraps the profile on its own target. */
  wrapId?: string
  /** Body whose surface shapes the end; the height then only tells the side of the profile plane. */
  upToSurfaceId?: string
  id: string
  segments?: number
}
/** Ordered, de-duplicated combination targets; empty for a new body. */
export function directExtrusionTargets(
  options: Pick<DirectExtrusionOptions, 'operation' | 'targetId' | 'targetIds'>,
): string[] {
  if (options.operation === 'new') return []
  const ids = [options.targetId, ...(options.targetIds ?? [])].filter(id => id)
  const duplicates = ids.filter((id, i) => ids.indexOf(id) !== i)
  if (duplicates.length)
    throw new DirectInputError('DIRECT_TARGET_BODY', 'Each target body may be selected only once.', undefined, [
      ...new Set(duplicates),
    ])
  if (!ids.length) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.')
  return ids
}
/**
 * C9 preview: swaps every combination target in the scene for its previewed result, so extra
 * `targetIds` change in the viewport before Apply. A target missing from the result (consumed
 * by a difference or an empty intersection) disappears; bodies that are not targets stay as is.
 */
export function previewTargetBodies<B extends { id: string }>(
  scene: readonly B[],
  targetIds: readonly string[],
  result: readonly B[] | null | undefined,
  primary?: { id: string; body: B | null },
): B[] {
  const replaced = new Map<string, B | null>()
  if (result) for (const id of targetIds) replaced.set(id, result.find(b => b.id === id) ?? null)
  if (primary) replaced.set(primary.id, primary.body)
  if (!replaced.size) return [...scene]
  return scene.flatMap(b => {
    if (!replaced.has(b.id)) return [b]
    const next = replaced.get(b.id)
    return next ? [next] : []
  })
}
function profileTool(
  document: DirectDocument,
  sketches: readonly DirectSketch[],
  { upToSurfaceId, height, offset }: DirectExtrusionOptions,
): NurbsBrep {
  if (!upToSurfaceId) return extrudeSketchProfile(sketches, height, offset)
  const body = document.bodies.find(b => b.id === upToSurfaceId)
  if (!body) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.')
  const plane = checkedPlane(sketches, 1, offset)
  const far = surfaceReach(plane, offset, body, height)
  return extrudeUpToSurface(body, plane, offset, far, h => extrudeSketchProfile(sketches, h, offset))
}
/** Shared preview/commit path; the input document is never changed. */
export function buildDirectExtrusion(document: DirectDocument, options: DirectExtrusionOptions): DirectBody | null {
  const sketches = options.sketchIds.map(id => {
    const s = document.sketches.find(s => s.id === id)
    if (!s) throw new DirectInputError('DIRECT_PROFILE_MISSING', 'Profile contour no longer exists.', undefined, [id])
    return s
  })
  const tool = options.wrapId
    ? wrapSketchProfile(
        sketches,
        options.height,
        document.bodies.find(b => b.id === (options.operation === 'new' ? options.wrapId : options.targetId)),
        options.operation,
      )
    : profileTool(document, sketches, options)
  const target = document.bodies.find(b => b.id === options.targetId)
  if (options.operation !== 'new' && !target) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.')
  let brep: NurbsBrep | undefined = tool
  if (options.operation !== 'new' && !options.wrapId && target?.brep)
    brep = booleanNurbsBrep(target.brep, tool, options.operation)
  if (!brep.bodies.length) return null
  const mesh = tessellateNurbsBrep(brep, options.segments ?? 8)
  let positions: Float64Array = mesh.positions.slice(),
    indices: Uint32Array = mesh.indices.slice()
  if (options.operation !== 'new' && target && !target.brep) {
    const result = booleanPolygonMeshes(target.mesh, { positions, indices }, options.operation)
    positions = result.positions
    indices = result.indices
    brep = undefined
    if (!indices.length) return null
  }
  if (options.operation === 'new') {
    return {
      id: options.id,
      name: `${sketches[0]!.name} · 3D`,
      mesh: { positions, indices },
      ...(brep ? { brep } : {}),
    }
  }
  const updated: DirectBody = { ...target!, mesh: { positions, indices } }
  delete updated.directJournal
  delete updated.featureHistory
  delete updated.exactFullRound
  if (brep) updated.brep = brep
  else delete updated.brep
  return updated
}
/** All targets are computed before the document changes, so a refusal on any target leaves every body intact. */
export function applyDirectExtrusionProfile(document: DirectDocument, options: DirectExtrusionOptions): DirectDocument {
  const targets = directExtrusionTargets(options)
  if (options.operation === 'new') {
    const body = buildDirectExtrusion(document, options)
    return parseDirectDocument(
      stringifyMeshJson({ ...document, bodies: [...document.bodies, ...(body ? [body] : [])] }),
    )
  }
  const missing = targets.filter(id => !document.bodies.some(b => b.id === id))
  if (missing.length) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.', undefined, missing)
  const results = new Map(
    targets.map(targetId => [targetId, buildDirectExtrusion(document, { ...options, targetId, targetIds: [] })]),
  )
  const next = {
    ...document,
    bodies: document.bodies.flatMap(b => {
      if (!results.has(b.id)) return [b]
      const body = results.get(b.id)
      return body ? [body] : []
    }),
  }
  return parseDirectDocument(stringifyMeshJson(next))
}
