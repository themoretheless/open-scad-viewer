import type { ResolvedRushGraphNurbs } from '../rushGraphNurbs'
import { evaluateRuledRegions } from './ruledRegions'
import { selectBrepEdges } from './selectBrepEdges'
import type { NurbsCurve } from '../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../kernel/nurbsSurface'
import { callGeometryRust, GeometryKernelError } from '../../kernel/geometry/kernel'
import {
  type NurbsBrep,
  type BoreEnd,
  ridgeCorner,
  finishBore,
  booleanNurbsBrep,
  checkSolidClearance,
  assembleSolids,
  moveWithClearance,
  chamferNurbsBrepEdges,
  filletNurbsBrepEdges,
  thickenSurface,
  makeRuledSolid,
  ruledBoolean,
  partitionRuledBoolean,
  sliceRuledSolid,
  miterShell,
} from '../../kernel/geometry/brep'
type Edit = Extract<
  ResolvedRushGraphNurbs['nodes'][number],
  {
    op:
      | 'brep_require_clearance'
      | 'brep_assemble_solids'
      | 'brep_move_with_clearance'
      | 'brep_boolean'
      | 'brep_chamfer'
      | 'brep_fillet'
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
    case 'brep_boolean':
      return { model: booleanNurbsBrep(body(n.inputs[0]), body(n.inputs[1]), n.operation) }
    case 'brep_chamfer': {
      const m = body(n.input)
      return { model: chamferNurbsBrepEdges(m, selectBrepEdges(m, n.edges), n.size) }
    }
    case 'brep_fillet': {
      const m = body(n.input)
      return { model: filletNurbsBrepEdges(m, selectBrepEdges(m, n.edges), n.radius, n.segments) }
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
