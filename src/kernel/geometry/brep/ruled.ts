import type { NurbsCurve } from '../../nurbsCurve'
import type { NurbsSurface } from '../../nurbsSurface'
import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'

export interface RuledStack {
  /** Each level contains the original indices of all coincident sections. */
  levels: number[][]
  /** Jacobian sign from the first level to the last in the returned order. */
  orientation: -1 | 1
  volumeCells: number
  orderCells: number
}

export interface RuledSolid {
  model: NurbsBrep
  stack: RuledStack
  /** One pair of level indices for each connected solid. */
  intervals: [number, number][]
}

export type RuledOperation = 'union' | 'intersection' | 'difference' | 'xor'

/** Prove exact common rulings and strict order in a globally embedded volume.
 * Clearance is measured along a ruling at matching parameters. */
export function inspectRuledStack(surfaces: NurbsSurface[], clearanceMm = 0, maxCells = 100000): RuledStack {
  return callGeometryRust('nurbs_ruled_stack', { surfaces, clearanceMm, maxCells })
}

/** Retain both caps and build their four side faces on the original knot domains. */
export function makeRuledSolid(
  surface: NurbsSurface,
  cap: NurbsSurface,
  toleranceMm = 1e-6,
  maxCells = 100000,
): RuledSolid {
  return callGeometryRust('brep_make_ruled_solid', { surface, cap, toleranceMm, maxCells })
}

/** Recheck all input shells before regularized CSG. Difference removes all
 * following operands from the first. XOR keeps odd material occupancy. */
export function ruledBoolean(operands: NurbsBrep[], operation: RuledOperation, maxCells = 100000): RuledSolid {
  return callGeometryRust('brep_ruled_boolean', { operands, operation, maxCells })
}

export type RuledRim = {
  pcurve: NurbsCurve
  /** The same arc in each input’s native domain. */
  pcurves: NurbsCurve[]
  curves: NurbsCurve[]
  seam: boolean
  adjacentPanel: number | null
  ranks: number[]
}
/** Native UV polygons or C + axisU cos(t) + axisV sin(t).
 * Polygon rings can have either orientation. */
export type RuledFootprint =
  | { surface: number; outer: [number, number][]; holes?: [number, number][][] }
  | { surface: number; center: [number, number]; axisU: [number, number]; axisV: [number, number] }
export interface RuledPartition {
  axis: 'u' | 'v'
  orientation: -1 | 1
  /** Per input, transpose then reverse in normalized parameters to reach the first input. */
  maps: { transpose: boolean; reverseU: boolean; reverseV: boolean; oppositeNormals: boolean }[]
  seamCount: number
  levels: number[][][]
  panels: RuledRim[][]
  /** Clockwise interior loops belonging to each outer panel. */
  holes: RuledRim[][][]
  /** Indices of the footprints containing each open panel. */
  footprints: number[][]
  work: number
}
export interface PartitionedRuledBody {
  model: NurbsBrep
  partition: RuledPartition
  intervals: [number, number][][]
}

/** Resolve an arrangement of rational seams. Outer loops are CCW in
 * native UV. Adjacent panels share an edge with opposite traversal. */
export function partitionRuledSurfaces(
  surfaces: NurbsSurface[],
  maxWork = 250000,
  footprints?: RuledFootprint[],
): RuledPartition {
  return callGeometryRust('nurbs_ruled_partition', { surfaces, maxWork, ...(footprints?.length ? { footprints } : {}) })
}
/** Trim and sew the original skins, accounting for any change in material
 * connectivity from one side of the intersection to the other. */
export function partitionRuledBoolean(
  operands: NurbsBrep[],
  operation: RuledOperation,
  maxWork = 250000,
): PartitionedRuledBody {
  return callGeometryRust('brep_ruled_partition_boolean', { operands, operation, maxWork })
}

export interface RuledSlice {
  below: NurbsBrep
  above: NurbsBrep
  inside: NurbsBrep
  outside: NurbsBrep
  curves: NurbsCurve[]
  regions: ('interior' | 'boundary' | 'exterior')[]
  partition: RuledPartition
}
/** Negative and positive closed material relative to Su cross Sv, the two
 * open cutter patches, and their common NURBS boundary, in one operation. */
export function sliceRuledSolid(model: NurbsBrep, surface: NurbsSurface, maxWork = 250000): RuledSlice {
  return callGeometryRust('brep_ruled_slice', { model, surface, maxWork })
}

export type RuledRule = {
  /** Between uses two surface indices. Clip uses a prior result and a
   * surface. Trim takes a prior result and a footprint index. The four binary operations take two earlier results. */
  operation: RuledOperation | 'between' | 'betweenAbove' | 'betweenBelow' | 'clipAbove' | 'clipBelow' | 'trim'
  first: number
  second: number
}
/** Reuse any preceding material in a graph of up to 64 indexed rules.
 * The last rule selects the retained material in the common partition. */
export function buildRuledRegions(
  surfaces: NurbsSurface[],
  rules: RuledRule[],
  toleranceMm = 1e-6,
  maxWork = 250000,
  footprints?: RuledFootprint[],
): PartitionedRuledBody {
  return callGeometryRust('brep_ruled_regions', {
    surfaces,
    rules,
    toleranceMm,
    maxWork,
    ...(footprints?.length ? { footprints } : {}),
  })
}

/** Section a composite material directly from its construction. Returned
 * pcurves, chart maps and levels include the cutter as the final surface. */
export function sliceRuledRegions(
  surfaces: NurbsSurface[],
  rules: RuledRule[],
  surface: NurbsSurface,
  toleranceMm = 1e-6,
  maxWork = 250000,
  footprints?: RuledFootprint[],
): RuledSlice {
  return callGeometryRust('brep_ruled_slice_regions', {
    surfaces,
    rules,
    surface,
    toleranceMm,
    maxWork,
    ...(footprints?.length ? { footprints } : {}),
  })
}
