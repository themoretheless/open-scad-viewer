import type { Value } from '../../rushGraphNurbsKernel'
import { tessellateNurbsBrep } from '../../../kernel/geometry/brep'
import { evaluateNurbsCurvePoints } from '../../../kernel/nurbsCurve'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import { tessellateSdfGpuAware as tessellateSdf } from '../../../kernel/geometry/sdf'
import { booleanPolygonMeshes, inspectPolygonMesh } from '../../../kernel/geometry/polygon'
import { tessellateNurbsSurface, thickenNurbsMesh } from '../../../kernel/geometry/tessellation'
import {
  meshToNurbs,
  meshToNurbsBrep,
  meshToSdf,
  meshToSubdivision,
  tessellateNurbsPatches,
} from '../../../kernel/geometry/reconstruction'
import { tessellateSubdivision } from '../../../kernel/geometry/subdivision'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Meshes, their reconstruction, subdivision and distance fields. */
export function buildMeshOrField(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { request, get, needMesh, needSdf, reconstructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'triangle_mesh': {
      const mesh = {
        positions: Float64Array.from(n.vertices.flat()),
        indices: Uint32Array.from(n.triangles.flat()),
      }
      result = { kind: 'mesh', data: { ...mesh, report: inspectPolygonMesh(mesh) } }
      break
    }
    case 'mesh_to_nurbs_brep':
      result = { kind: 'brep', data: meshToNurbsBrep(needMesh(n.input)) }
      break
    case 'mesh_to_sdf':
      result = { kind: 'sdf', data: meshToSdf(needMesh(n.input)) }
      break
    case 'mesh_to_subdivision': {
      const fitted = meshToSubdivision(needMesh(n.input), n.iterations)
      const { cage, ...report } = fitted
      reconstructionReports[key] = report
      result = { kind: 'subdivision', data: cage }
      break
    }
    case 'subdivision_tessellate': {
      const v = get(n.input)
      if (v.kind !== 'subdivision') throw new Error('Expected subdivision cage')
      result = { kind: 'mesh', data: tessellateSubdivision(v.data, n.levels) }
      break
    }
    case 'mesh_to_nurbs':
      result = { kind: 'patches', data: meshToNurbs(needMesh(n.input)) }
      break
    case 'mesh_fit_nurbs':
      result = { kind: 'patches', data: meshToNurbs(needMesh(n.input), 'point_normal', n.max_deviation) }
      break
    case 'nurbs_patches_tessellate': {
      const v = get(n.input)
      if (v.kind !== 'patches') throw new Error('Expected NURBS patch set')
      result = {
        kind: 'mesh',
        data: tessellateNurbsPatches(v.data, n.segments, !!request.display),
      }
      break
    }
    case 'subdivision':
      result = { kind: 'mesh', data: tessellateSubdivision({ vertices: n.vertices, faces: n.faces }, n.levels) }
      break
    case 'sdf_sphere':
      result = { kind: 'sdf', data: { kind: 'sphere', center: n.center, radius: n.radius } }
      break
    case 'sdf_box':
      result = { kind: 'sdf', data: { kind: 'box', center: n.center, half_size: n.half_size } }
      break
    case 'sdf_torus':
      result = {
        kind: 'sdf',
        data: { kind: 'torus', center: n.center, major_radius: n.major_radius, minor_radius: n.minor_radius },
      }
      break
    case 'sdf_union':
    case 'sdf_intersection':
    case 'sdf_difference':
      result = {
        kind: 'sdf',
        data: {
          kind: n.op === 'sdf_union' ? 'union' : n.op === 'sdf_intersection' ? 'intersection' : 'difference',
          a: needSdf(n.inputs[0]),
          b: needSdf(n.inputs[1]),
        },
      }
      break
    case 'sdf_smooth_union':
      result = {
        kind: 'sdf',
        data: { kind: 'smooth_union', a: needSdf(n.inputs[0]), b: needSdf(n.inputs[1]), radius: n.radius },
      }
      break
    case 'sdf_offset':
      result = { kind: 'sdf', data: { kind: 'offset', input: needSdf(n.input), distance: n.distance } }
      break
    case 'sdf_translate':
      result = { kind: 'sdf', data: { kind: 'translate', input: needSdf(n.input), vector: n.vector } }
      break
    case 'sdf_tessellate':
      result = { kind: 'mesh', data: tessellateSdf(needSdf(n.input), { min: n.min, max: n.max, cells: n.cells }) }
      break
    default:
      return undefined
  }
  return result
}

/** Tessellation and mesh operations. */
export function buildDisplayMesh(n: NativeNode, _key: string, ctx: ResolverContext): Value | undefined {
  const { get, needCurve, needSurface, needMesh, transferredTrimLoops } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_tessellate': {
      const input = get(n.input)
      if (input.kind !== 'brep') throw new Error('Expected a B-rep model')
      result = {
        kind: 'mesh',
        data:
          n.edge_tolerance_mm === undefined && input.displayMesh?.segments === n.segments
            ? input.displayMesh.mesh
            : tessellateNurbsBrep(input.data, n.segments, n.edge_tolerance_mm),
      }
      break
    }
    case 'tessellate': {
      if (n.trim && n.trim_curves) throw new Error('Use only one trim representation.')
      const sample = (id: string) => {
        const c = needCurve(id)
        if (c.controlPoints[0]!.length !== 2) throw new Error('UV trim requires a 2D curve.')
        const a = c.knots[c.degree]!,
          b = c.knots[c.controlPoints.length]!
        const params = [a, b, ...Array.from({ length: n.trim_segments }, (_, i) => a + ((b - a) * i) / n.trim_segments)]
        const pts = evaluateNurbsCurvePoints(c, params),
          first = pts[0]!,
          last = pts[1]!
        if (Math.hypot(...first.map((v, i) => v - last[i]!)) > 1e-9) throw new Error('UV trim curve must be closed.')
        return pts.slice(2)
      }
      const surface = needSurface(n.input)
      const rings = transferredTrimLoops.get(n.input)
      const sampleRing = (ring: NurbsCurve[]) =>
        ring.flatMap(curve => {
          const start = curve.knots[curve.degree]!
          const end = curve.knots[curve.controlPoints.length]!
          const spans = curve.knots.slice(curve.degree, curve.controlPoints.length).filter(t => t >= start && t < end)
          const parameters = new Set(spans)
          if (curve.degree > 1) {
            for (let i = 0; i < n.trim_segments; i++) {
              parameters.add(start + ((end - start) * i) / n.trim_segments)
            }
          }
          return evaluateNurbsCurvePoints(
            curve,
            [...parameters].sort((a, b) => a - b),
          )
        })
      const trim = n.trim_curves
        ? { outer: sample(n.trim_curves.outer), holes: n.trim_curves.holes.map(sample) }
        : (n.trim ?? (rings ? { outer: sampleRing(rings[0]!), holes: rings.slice(1).map(sampleRing) } : undefined))
      result = {
        kind: 'mesh',
        data: tessellateNurbsSurface(surface, {
          segmentsU: n.segments_u,
          segmentsV: n.segments_v,
          ...(trim ? { trim } : {}),
        }),
      }
      break
    }
    case 'mesh_boolean':
      result = {
        kind: 'mesh',
        data: booleanPolygonMeshes(
          needMesh(n.inputs[0]),
          needMesh(n.inputs[1]),
          n.operation,
          n.relative_tolerance === undefined ? {} : { relativeTolerance: n.relative_tolerance },
        ),
      }
      break
    case 'thicken':
      result = { kind: 'mesh', data: thickenNurbsMesh(needMesh(n.input), n.vector) }
      break
    default:
      return undefined
  }
  return result
}
