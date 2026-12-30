import type { ResolvedRushGraphNurbs } from '../rushGraphNurbs'
import { evaluateRuledRegions } from './ruledRegions'
import { type BrepEdgeQuery, selectBrepEdges } from './selectBrepEdges'
import type { NurbsCurve } from '../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../kernel/nurbsSurface'
import { callGeometryRust, GeometryKernelError } from '../../kernel/geometry/kernel'
import { rethrowUnlessRefusal } from '../../kernel/geometry/kernelRefusal'
import { measureSolidDistance } from '../../kernel/solidDistance'
import { measureShellDistance } from '../../kernel/solidMeasurements'
import { DEFAULT_VOLUME_VALIDITY_LIMITS } from '../../kernel/solidDistanceLimits'
import {
  type NurbsBrep,
  type BoreEnd,
  ridgeCorner,
  finishBore,
  generalEdgeFinish,
  smoothEdgeFinish,
  taperedEdgeRound,
  booleanNurbsBrep,
  checkSolidClearance,
  assembleSolids,
  moveWithClearance,
  turnWithClearance,
  chamferNurbsBrepEdges,
  filletNurbsBrepEdges,
  thickenSurface,
  makeRuledSolid,
  ruledBoolean,
  partitionRuledBoolean,
  sliceRuledSolid,
  miterShell,
} from '../../kernel/geometry/brep'
/** Bodies that the constructor for convex prisms refuses are finished by the general one. */
function orGeneral(m: NurbsBrep, edges: number[], size: number, kind: 'fillet' | 'chamfer', prism: () => NurbsBrep) {
  try {
    return prism()
  } catch (error) {
    rethrowUnlessRefusal(error)
    return generalEdgeFinish(m, edges, size, kind).model
  }
}
/**
 * The sizes at the first and the second vertex of one edge. A query with a direction names its ends:
 * the first size is where the direction starts.
 */
function alongEdge(
  m: NurbsBrep,
  selection: number[] | BrepEdgeQuery,
  edges: number[],
  sizes: [number, number],
): [number, number] {
  if (edges.length !== 1) throw Error(`Two different sizes need exactly one edge; ${edges.length} are selected`)
  const direction = Array.isArray(selection) ? undefined : selection.direction
  if (!direction) return sizes
  const [a, b] = m.edges[edges[0]!]!.vertices.map(v => m.vertices[v]!.point)
  const ahead = direction.reduce((sum, d, i) => sum + d * (b![i]! - a![i]!), 0)
  return ahead < 0 ? [sizes[1], sizes[0]] : sizes
}
type Edit = Extract<
  ResolvedRushGraphNurbs['nodes'][number],
  {
    op:
      | 'brep_require_clearance'
      | 'brep_measure_distance'
      | 'brep_assemble_solids'
      | 'brep_move_with_clearance'
      | 'brep_turn_with_clearance'
      | 'brep_boolean'
      | 'brep_chamfer'
      | 'brep_fillet'
      | 'brep_smooth_edge'
      | 'brep_graph_column'
      | 'brep_ruled_solid'
      | 'brep_ruled_between'
      | 'brep_ruled_trim'
      | 'brep_ruled_ellipse'
      | 'brep_ruled_boolean'
      | 'brep_ruled_slice'
      | 'brep_ridge_corner'
      | 'brep_finish_bore'
      | 'brep_miter_shell'
      | 'brep_thicken_surface'
  }
>

function boreProfile(kind: BoreEnd['kind'], dims: number[]): BoreEnd {
  if (kind === 'sharp' && dims.length === 0) return { kind }
  if (kind === 'round' && dims.length === 1) return { kind, radiusMm: dims[0]! }
  if (kind === 'counterbore' && dims.length === 2) return { kind, radiusMm: dims[0]!, depthMm: dims[1]! }
  if (kind === 'chamfer' && dims.length === 2) return { kind, widthMm: dims[0]!, depthMm: dims[1]! }
  throw Error('Wrong number of dimensions for bore end ' + kind)
}

type ClearanceEdit = Extract<
  Edit,
  {
    op:
      | 'brep_move_with_clearance'
      | 'brep_turn_with_clearance'
      | 'brep_assemble_solids'
      | 'brep_require_clearance'
      | 'brep_measure_distance'
  }
>

/** Keeps the body only when the requested gap is proved; a measurement always keeps it. */
function clearanceEdit(
  n: ClearanceEdit,
  body: (id: string) => NurbsBrep,
  curve: (id: string) => NurbsCurve,
): { model: NurbsBrep; report: object } {
  switch (n.op) {
    case 'brep_move_with_clearance': {
      const { model, report } = moveWithClearance(
        body(n.inputs[0]),
        body(n.inputs[1]),
        curve(n.inputs[2]),
        n.minimum_mm,
        n.max_work,
      )
      if (!model) {
        const interval = report.intervals.at(-1)
        throw Error(`Path clearance unproved on [${interval?.parameter.join(', ')}] (${report.status})`)
      }
      return { model, report }
    }
    case 'brep_turn_with_clearance': {
      const { model, report } = turnWithClearance(body(n.inputs[0]), body(n.inputs[1]), {
        originMm: n.origin_mm,
        axis: n.axis,
        angleDeg: n.angle_deg,
        shiftMm: n.shift_mm,
        minimumMm: n.minimum_mm,
        maxWork: n.max_work,
      })
      if (!model) {
        const interval = report.intervals.at(-1)
        throw Error(`Turn clearance unproved on [${interval?.degrees.join(', ')}] degrees (${report.status})`)
      }
      return { model, report }
    }
    case 'brep_assemble_solids': {
      const { model, report } = assembleSolids(
        n.inputs.map(id => body(id)),
        n.minimum_mm,
        n.max_work,
      )
      if (!model) {
        const pair = report.blockingPair?.map(index => index + 1).join(' and ')
        throw Error(`Assembly clearance ${n.minimum_mm} mm unproved for parts ${pair} (${report.status})`)
      }
      return { model, report }
    }
    case 'brep_require_clearance': {
      const model = body(n.inputs[0])
      const report = checkSolidClearance(model, body(n.inputs[1]), n.minimum_mm, n.max_work)
      if (report.status !== 'clear')
        throw Error(
          `Required clearance ${n.minimum_mm} mm is unproved (${report.status}, lower bound ${report.lowerMm} mm)`,
        )
      return { model, report }
    }
    case 'brep_measure_distance': {
      const model = body(n.inputs[0])
      const common = {
        a: model,
        b: body(n.inputs[1]),
        toleranceMm: n.tolerance_mm,
        toleranceUv: 1e-8,
        maxCells: n.max_cells,
        maxDomainCells: 1_000_000,
      }
      const solid = measureSolidDistance({
        ...common,
        maxPairs: 100,
        maxContactPairs: 1_000,
        validityLimits: DEFAULT_VOLUME_VALIDITY_LIMITS,
      })
      // Rounded edges leave a volume unproved. Its boundary can still be measured; the report says so.
      const report =
        solid.reason === 'volume-validity-unproven'
          ? { ...measureShellDistance(common), sewn: solid.sewn ?? null }
          : solid
      return { model, report }
    }
  }
}

export function retainedEdit(
  n: Edit,
  body: (id: string) => NurbsBrep,
  surface: (id: string) => NurbsSurface,
  nodes: ReadonlyMap<string, ResolvedRushGraphNurbs['nodes'][number]>,
  curve: (id: string) => NurbsCurve,
): { model: NurbsBrep; report?: object } {
  switch (n.op) {
    case 'brep_finish_bore': {
      const c = n.channel_mm
      const { model, report } = finishBore(body(n.input), {
        boreRadiusMm: n.bore_radius_mm,
        ...(n.cut_height_mm === undefined ? {} : { cutHeightMm: n.cut_height_mm }),
        ends: [boreProfile(n.bottom_end, n.bottom_sizes_mm), boreProfile(n.top_end, n.top_sizes_mm)],
        ...(c === undefined ? {} : { channel: { radiiMm: [c[0], c[1]], zMm: [c[2], c[3]] } }),
      })
      return { model, report }
    }
    case 'brep_ridge_corner': {
      return ridgeCorner({
        action: 'round',
        stock: { apex: n.apex, rim: n.rim, baseZMm: n.base_z_mm, toleranceMm: n.tolerance_mm },
        plan: {
          radiiMm: n.radii_mm,
          transitionMm: n.transition_mm,
          trimToWalls: n.trim_to_walls,
          ...(n.crown_radius_mm === undefined ? {} : { crownRadiusMm: n.crown_radius_mm }),
        },
      })
    }
    case 'brep_move_with_clearance':
    case 'brep_turn_with_clearance':
    case 'brep_assemble_solids':
    case 'brep_require_clearance':
    case 'brep_measure_distance':
      return clearanceEdit(n, body, curve)
    case 'brep_boolean':
      return { model: booleanNurbsBrep(body(n.inputs[0]), body(n.inputs[1]), n.operation) }
    case 'brep_chamfer': {
      const m = body(n.input)
      const edges = selectBrepEdges(m, n.edges)
      return { model: orGeneral(m, edges, n.size, 'chamfer', () => chamferNurbsBrepEdges(m, edges, n.size)) }
    }
    case 'brep_fillet': {
      const m = body(n.input)
      const edges = selectBrepEdges(m, n.edges)
      if (n.end_radius !== undefined && n.end_radius !== n.radius) {
        const radii = alongEdge(m, n.edges, edges, [n.radius, n.end_radius])
        return { model: taperedEdgeRound(m, edges[0]!, radii).model }
      }
      const prism = () => filletNurbsBrepEdges(m, edges, n.radius, n.segments)
      return { model: orGeneral(m, edges, n.radius, 'fillet', prism) }
    }
    case 'brep_smooth_edge': {
      const m = body(n.input)
      const edges = selectBrepEdges(m, n.edges)
      const sizes: [number, number] = [n.setback, n.end_setback ?? n.setback]
      const setbacks = sizes[0] === sizes[1] ? sizes : alongEdge(m, n.edges, edges, sizes)
      return { model: smoothEdgeFinish(m, edges, setbacks).model }
    }
    case 'brep_ruled_solid': {
      const { model, ...report } = makeRuledSolid(
        surface(n.inputs[0]),
        surface(n.inputs[1]),
        n.tolerance_mm,
        n.max_cells,
      )
      return { model, report }
    }
    case 'brep_ruled_ellipse':
    case 'brep_ruled_trim':
    case 'brep_ruled_between':
      return evaluateRuledRegions(n, nodes, surface, n.max_work)
    case 'brep_ruled_slice': {
      const model = body(n.inputs[0])
      const cutter = surface(n.inputs[1])
      let result
      try {
        result = sliceRuledSolid(model, cutter, n.max_work)
      } catch (e) {
        if (!(e instanceof GeometryKernelError) || e.code !== 'BREP_RULED_UNPROVED') throw e
        return evaluateRuledRegions(n, nodes, surface, n.max_work)
      }
      const { regions, curves, partition } = result
      return { model: result[n.part], report: { part: n.part, regions, curves, partition } }
    }
    case 'brep_ruled_boolean': {
      const inputs = n.inputs.map(id => body(id))
      try {
        const { model, ...report } = ruledBoolean(inputs, n.operation, n.max_cells)
        return { model, report }
      } catch (e) {
        if (!(e instanceof GeometryKernelError)) throw e
        if (e.code === 'BREP_RULED_UNPROVED') return evaluateRuledRegions(n, nodes, surface, n.max_cells)
        if (inputs.length > 8 || !['NURBS_RULED_ORDER_UNRESOLVED', 'NURBS_RULED_INPUT'].includes(e.code)) throw e
        const { model, ...report } = partitionRuledBoolean(inputs, n.operation, n.max_cells)
        return { model, report }
      }
    }
    case 'brep_graph_column':
      return callGeometryRust('brep_make_graph_solid', {
        roof: surface(n.input),
        floorMm: n.floor_mm,
        toleranceMm: n.tolerance_mm,
      })
    case 'brep_miter_shell': {
      const { model, ...report } = miterShell(body(n.input), n.openings, n.thickness_mm, n.shell_direction, n.max_cells)
      return { model, report }
    }
    case 'brep_thicken_surface': {
      const { model, ...report } = thickenSurface(surface(n.input), n.thickness_mm, {
        requireSolid: true,
        normalToleranceMm: n.normal_tolerance_mm,
        toleranceMm: n.tolerance_mm,
        maxCells: n.max_cells,
      })
      if (!model || !report.solidGeometryCertified) throw Error('NURBS patch thickening failed (' + report.stop + ')')
      return { model, report }
    }
  }
}
