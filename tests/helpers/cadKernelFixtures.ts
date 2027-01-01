import { readFileSync } from 'node:fs'
import { createBrepBox, createBrepFrustum, createBrepSphere } from '../../src/kernel/geometry/brep'
import { exportDirectStepV9, exportSharedStepAssembly } from '../../src/kernel/cadNurbsStep'
import type { ToolMatrixFixture } from './mcpCoverageFixtures'
import { circularTool, saddle, section } from './ruledFixtures'

const knots = [0, 0, 1, 1]
const line = (a: number[], b: number[]) => ({ degree: 1, knots, controlPoints: [a, b], weights: [1, 1] })
const outer = [
  [0, 0],
  [1, 0],
  [1, 1],
  [0, 1],
]
const xyz = outer.map(([u, v]) => [u, v, 0.25])
export const xySurface = {
  degreeU: 1,
  degreeV: 1,
  knotsU: knots,
  knotsV: knots,
  controlPoints: [
    [xyz[0], xyz[3]],
    [xyz[1], xyz[2]],
  ],
  weights: [
    [1, 1],
    [1, 1],
  ],
}
export const cuttingSheet = {
  vertices: xyz.map(point => ({ point })),
  edges: xyz.map((p, i) => ({ vertices: [i, (i + 1) % 4], curve: line(p, xyz[(i + 1) % 4]) })),
  loops: [{ coedges: outer.map((p, i) => ({ edge: i, reversed: false, pcurve: line(p, outer[(i + 1) % 4]) })) }],
  faces: [{ surface: xySurface, outer: 0, holes: [] }],
  shells: [{ faces: [{ face: 0, reversed: false }], closed: false }],
  bodies: [],
  toleranceMm: 1e-7,
}
/** A sheet on a bilinear patch, given by its corners along U and V. */
export function flatSheet(net: number[][][]) {
  const ring = [net[0][0], net[1][0], net[1][1], net[0][1]]
  return {
    ...cuttingSheet,
    vertices: ring.map(point => ({ point })),
    edges: ring.map((p, i) => ({ vertices: [i, (i + 1) % 4], curve: line(p, ring[(i + 1) % 4]) })),
    faces: [{ surface: { ...xySurface, controlPoints: net }, outer: 0, holes: [] }],
  }
}
/** Six unsewn sides of a box, each short of its edges by `short` mm and looking outwards. */
export function separateBoxSides(corner: number[], short: number) {
  const side = (axis: number, high: boolean) => {
    const [p, q] = high ? [(axis + 1) % 3, (axis + 2) % 3] : [(axis + 2) % 3, (axis + 1) % 3]
    const at = (a: number, b: number) => {
      const point = [0, 0, 0]
      point[axis] = high ? corner[axis]! : 0
      point[p!] = a ? corner[p!]! - short : short
      point[q!] = b ? corner[q!]! - short : short
      return point
    }
    return flatSheet([
      [at(0, 0), at(0, 1)],
      [at(1, 0), at(1, 1)],
    ])
  }
  return [0, 1, 2].flatMap(axis => [side(axis, false), side(axis, true)])
}
const dividedVertices = [...outer, [0.5, 0], [0.5, 1]]
const dividedPoles = dividedVertices.map(([u, v]) => [u, v, 0.25])
const dividedEdges = [
  [0, 4],
  [4, 5],
  [5, 3],
  [3, 0],
  [4, 1],
  [1, 2],
  [2, 5],
]
const dividedRings = [
  [0, 1, 2, 3],
  [4, 5, 6, 1],
]
const halfRegions = dividedRings.map((ring, i) => ({
  outer: ring.map(j => dividedVertices[dividedEdges[j][i === 1 && j === 1 ? 1 : 0]]),
}))
const dividedSheet = {
  ...cuttingSheet,
  vertices: dividedPoles.map(point => ({ point })),
  edges: dividedEdges.map(([a, b]) => ({ vertices: [a, b], curve: line(dividedPoles[a], dividedPoles[b]) })),
  loops: dividedRings.map((ring, i) => ({
    coedges: ring.map((edge, j) => {
      const uv = halfRegions[i].outer
      return { edge, reversed: i === 1 && edge === 1, pcurve: line(uv[j], uv[(j + 1) % 4]) }
    }),
  })),
  faces: [0, 1].map(outer => ({ surface: xySurface, outer, holes: [] })),
  shells: [{ closed: false, faces: [0, 1].map(face => ({ face, reversed: false })) }],
}
export const adjacentSheet = structuredClone(cuttingSheet)
// Structured cloning preserves shared XYZ poles in the edge and face definitions.
for (const vertex of adjacentSheet.vertices) vertex.point[0] += 1
export const tangentCurve = {
  degree: 2,
  knots: [0, 0, 0, 1, 1, 1],
  controlPoints: [
    [0, 0, 1],
    [1, 0, -2],
    [2, 0, 4],
  ],
  weights: [1, 1, 1],
}
export const quadraticPatch = {
  degreeU: 2,
  degreeV: 2,
  knotsU: [0, 0, 0, 1, 1, 1],
  knotsV: [0, 0, 0, 1, 1, 1],
  controlPoints: [1, -2, 4].map((x, i) => [4, -6, 9].map((y, j) => [i / 2, j / 2, x + y])),
  weights: [
    [1, 1, 1],
    [1, 1, 1],
    [1, 1, 1],
  ],
}
const lowerRoof = { ...xySurface, controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, 1 + (x * y) / 4])) }
const upperRoof = { ...xySurface, controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, 2 + (x * y) / 4])) }
const plane = { normal: [0, 0, 1], offset: 0 }
export const ridgeStock = {
  apex: [0, 0, 18],
  rim: [
    [-12, -12, 6],
    [12, -12, 6],
    [12, 12, 6],
    [-12, 12, 6],
  ],
  baseZMm: 0,
  toleranceMm: 1e-7,
}

const fixture = (validArgs: Record<string, unknown>, invalidArgs: Record<string, unknown> = {}): ToolMatrixFixture => ({
  validArgs,
  invalidArgs,
})
const box = () => createBrepBox([0, 0, 0], [25.4, 2, 3])
const reducibleCone = () => {
  const model = createBrepFrustum(3, 1, 5)
  const index = model.faces.findIndex(face => face.surface.degreeU === 2 && face.surface.degreeV === 1)
  if (index < 0) throw Error('frustum side face is missing')
  const surface = structuredClone(model.faces[index]!.surface)
  surface.knotsV = [0, 0, 0.375, 1, 1]
  for (const [i, row] of surface.controlPoints.entries()) {
    const weights = surface.weights[i]!
    const [a, b] = [row[0]!, row[1]!]
    row.splice(
      1,
      0,
      a.map((x, j) => 0.625 * x + 0.375 * b[j]! + (i === 1 && j === 0 ? 2e-5 : 0)),
    )
    weights.splice(1, 0, weights[0]!)
  }
  return surface
}
const ring = { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 3, minor: 1 }
const link = { ...ring, minor: 0.5 }
/** Ruled models for tool fixtures, built through the MCP bridge in `beforeAll`. */
export const ruledModelCache: Partial<Record<'a' | 'b' | 'c' | 'd', unknown>> = {}
export const occurrences = [0, 76.2].map(x => ({
  definition: 0,
  transform: [
    [1, 0, 0, x],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ],
}))
export const ap242LodText = () =>
  readFileSync(new URL('../../crates/cad-step/tests/fixtures/tessellated-ap242.step', import.meta.url), 'utf8')
const triangle = { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0], indices: [0, 1, 2] }

export const cadKernelFixtures: Record<string, ToolMatrixFixture> = {
  brep_qualify_closed: {
    get validArgs() {
      return { model: box() }
    },
    invalidArgs: {},
  },
  brep_rebuild_material: {
    get validArgs() {
      return { model: box() }
    },
    invalidArgs: {},
  },
  brep_classify_point: {
    get validArgs() {
      return { model: box(), point: [1, 1, 1] }
    },
    invalidArgs: {},
  },
  brep_ray_material: {
    get validArgs() {
      return { model: box(), origin: [-2, 1, 1], direction: [2, 0, 0], endParameter: 3 }
    },
    invalidArgs: {},
  },
  brep_sheet_compound: fixture({ definitions: [cuttingSheet, adjacentSheet] }),
  brep_free_edges: fixture({ model: cuttingSheet }),
  brep_split_edge: fixture({ model: cuttingSheet, edge: 1, parameter: 0.5 }),
  brep_sew_free_edges: fixture({ model: cuttingSheet, userCapMm: 1e-7, cumulativeCapMm: 0 }),
  brep_close_gaps: fixture({ model: cuttingSheet, maxGapMm: 0.1, maxMoveMm: 0.4 }),
  brep_fill_holes: fixture({ model: cuttingSheet, join: 'best' }),
  brep_check_faces: fixture({ model: cuttingSheet }),
  subdivision_to_brep: fixture({
    cage: {
      vertices: [0, 1, 2, 3, 4, 5, 6, 7].map(i => [(i & 1) * 10, ((i >> 1) & 1) * 10, (i >> 2) * 10]),
      faces: [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
      ],
    },
  }),
  brep_verify_sewn_chain: {
    get validArgs() {
      return JSON.parse(readFileSync(new URL('../fixtures/cad-kernel/adjacent-sheets.json', import.meta.url), 'utf8'))
    },
    invalidArgs: {},
  },
  cad_parse_quantity: fixture({ text: '2*r+1in', unit: 'cm', variables: { r: 12.7 } }),
  nurbs_patches_tessellate: fixture({ patches: { patches: [xySurface], faceIds: [4] }, segments: [2, 3] }),
  nurbs_extract_bezier: fixture({ query: { kind: 'surface', surface: xySurface } }),
  nurbs_derivatives: fixture({
    query: { kind: 'surface', surface: xySurface, order: 2, samples: [{ u: 0.25, v: 0.75 }] },
  }),
  nurbs_export_step_splines: fixture({ geometry: { kind: 'surfaces', surfaces: [xySurface] } }),
  nurbs_import_step_splines: {
    get validArgs() {
      return {
        text: readFileSync(
          new URL('../../crates/cad-step/tests/fixtures/nurbs-wire-ap242.step', import.meta.url),
          'utf8',
        ),
      }
    },
    invalidArgs: {},
  },
  nurbs_normal_margin: fixture({ surface: xySurface }),
  nurbs_surface_self_intersection_audit: fixture({ surface: xySurface }),
  nurbs_surface_iso_self_intersection_audit: fixture({ surface: xySurface, axis: 0, parameter: 0.5 }),
  nurbs_recognize_surface: fixture({ surface: xySurface, toleranceMm: 1e-7 }),
  nurbs_analytic_section: fixture({
    first: { kind: 'plane', normal: [3, 0, 4], offset: 0 },
    second: { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 5, minor: 3 },
    samples: [
      [0, 0],
      [0.25, 0],
      [0.5, 0],
      [1, 1],
    ],
  }),
  nurbs_quadratic_contacts: fixture(
    { surface: quadraticPatch, plane },
    { surface: quadraticPatch, plane, second: xySurface },
  ),
  nurbs_intersect: fixture({ query: { kind: 'curve_plane', curve: tangentCurve, plane } }),
  nurbs_section_trace: fixture({
    trace: { kind: 'line', surface: xySurface, plane: { ...plane, offset: 0.25 }, start: [0, 0], end: [1, 1] },
    action: 'evaluate',
    fraction: 0.5,
  }),
  nurbs_extend_curve: fixture({ curve: line([0, 0, 0], [1, 0, 0]), end: 'start', targetParameter: -1 }),
  nurbs_extend_surface: fixture({ surface: xySurface, axis: 'u', end: 'stop', lengthMm: 1 }),
  brep_make_graph_solid: fixture({ roof: upperRoof, floorMm: 0 }),
  brep_graph_snapshot: fixture({
    action: 'capture',
    first: { roof: upperRoof, floorMm: 0 },
    second: { roof: lowerRoof, floorMm: 0 },
    operation: 'xor',
  }),
  brep_graph_boolean: fixture({
    first: { roof: upperRoof, floorMm: 0 },
    second: { roof: lowerRoof, floorMm: 0 },
    operation: 'difference',
  }),
  nurbs_graph_clearance: fixture({ lower: lowerRoof, upper: upperRoof, clearanceMm: 0.5 }),
  nurbs_graph_section: fixture({
    first: {
      degreeU: 2,
      degreeV: 2,
      knotsU: [0, 0, 0, 1, 1, 1],
      knotsV: [0, 0, 0, 1, 1, 1],
      controlPoints: [0.25, -0.25, 0.25].map((u, i) =>
        [0.25, -0.25, 0.25].map((v, j) => [i / 2, j / 2, 0.25 + u + v - 0.0625]),
      ),
      weights: Array.from({ length: 3 }, () => [1, 1, 1]),
    },
    second: xySurface,
  }),
  nurbs_restrict_surface: fixture({ surface: xySurface, domain: [0.25, 0.75, 0, 0.5], toleranceMm: 0 }),
  nurbs_lift_pcurve: fixture({ surface: xySurface, pcurve: line([0, 0], [1, 1]) }),
  nurbs_verify_edge: fixture({
    surface: xySurface,
    pcurve: line([0, 0], [1, 1]),
    curve: line([0.75, 0.75, 0.25], [0.25, 0.25, 0.25]),
    sourceInterval: [0.25, 0.75],
    reversed: true,
  }),
  nurbs_partition_surface: fixture({ surface: xySurface, plane: { normal: [1, 0, 0], offset: 0.25 } }),
  nurbs_compare_surfaces: fixture({
    first: xySurface,
    second: { ...xySurface, knotsU: [-3, -3, 5, 5], controlPoints: [...xySurface.controlPoints].reverse() },
    firstPoints: [[0.25, 0.5]],
    secondPoints: [[-1, 0.5]],
  }),
  nurbs_affine_chart: fixture({ surface: xySurface, points: [[0.25, 0.5, 1]] }),
  brep_step_pmi: {
    get validArgs() {
      return {
        action: 'read',
        text: readFileSync(
          new URL('../../crates/cad-step/tests/fixtures/curved-bracket-ap242.step', import.meta.url),
          'utf8',
        ),
      }
    },
    invalidArgs: { action: 'read', text: '' },
  },
  brep_nurbs_import_step_lod0: {
    get validArgs() {
      return { text: ap242LodText() }
    },
    invalidArgs: {},
  },
  brep_nurbs_export_step_lod0: {
    get validArgs() {
      return { text: ap242LodText(), shellEntityId: 4 }
    },
    invalidArgs: {},
  },
  brep_nurbs_step_lod0_hausdorff_estimate: fixture({ exactMesh: triangle, lod0Mesh: triangle }),
  brep_exchange_export: {
    get validArgs() {
      return { model: box(), format: 'iges', units: 'cm' }
    },
    invalidArgs: {},
  },
  brep_exchange_import: {
    get validArgs() {
      return { text: exportDirectStepV9(box()).text, format: 'step' }
    },
    invalidArgs: {},
  },
  brep_export_step_assembly: {
    get validArgs() {
      return { definitions: [box()], occurrences, units: 'in' }
    },
    invalidArgs: {},
  },
  brep_import_step_assembly: {
    get validArgs() {
      return { text: exportSharedStepAssembly([box()], occurrences) }
    },
    invalidArgs: {},
  },
  nurbs_trimmed_moments: fixture({ surface: xySurface, loops: [outer.map((p, i) => line(p, outer[(i + 1) % 4]))] }),
  brep_inspect_defects: {
    get validArgs() {
      return { model: box() }
    },
    invalidArgs: {},
  },
  brep_sew: {
    get validArgs() {
      const model = box()
      return { model, userCapMm: 3 * model.toleranceMm, cumulativeCapMm: 100 * model.toleranceMm }
    },
    invalidArgs: { model: cuttingSheet },
  },
  brep_support_contact: {
    get validArgs() {
      return { first: cuttingSheet, second: createBrepSphere(0.25), normal: [0, 0, 1] }
    },
    invalidArgs: {},
  },
  brep_extract_body: {
    get validArgs() {
      return { model: box(), bodyIndex: 0 }
    },
    invalidArgs: {},
  },
  brep_mass_bounds: {
    get validArgs() {
      return { model: box() }
    },
    invalidArgs: {},
  },
  brep_make_primitive: fixture({ shape: { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 3, minor: 1 } }),
  brep_direct_edit: fixture({
    model: { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 7, minor: 2 },
    edit: { kind: 'offset', scope: 'carrier', face: 3, distanceMm: 0.5 },
  }),
  brep_direct_history: fixture({
    action: 'create',
    model: { kind: 'block', min: [0, 0, 0], max: [4, 6, 8] },
  }),
  brep_feature_history: fixture({
    action: 'create',
    kind: 'bore',
    stock: { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 10, outerRadius: 12, innerRadius: 5 },
    plan: { boreRadiusMm: 5, ends: [{ kind: 'sharp' }, { kind: 'round', radiusMm: 1 }] },
  }),
  brep_edge_chords: fixture({
    model: { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 10, outerRadius: 12, innerRadius: 5 },
    edgeToleranceMm: 0.01,
  }),
  brep_finish_bore: fixture({
    model: { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 10, outerRadius: 12, innerRadius: 5 },
    ends: [{ kind: 'sharp' }, { kind: 'round', radiusMm: 1 }],
    boreRadiusMm: 5,
  }),
  brep_ridge_corner: fixture({ action: 'stock', stock: ridgeStock }),
  brep_miter_shell: {
    get validArgs() {
      return { model: createBrepBox([0, 0, 0], [10, 8, 6]), openings: [0, 2], direction: 'inward', thicknessMm: 1 }
    },
    invalidArgs: {},
  },
  brep_check_clearance: fixture({
    first: ring,
    second: { kind: 'torus', center: [3, 0, 0], axis: [0, -1, 0], major: 2, minor: 0.5 },
    minimumMm: 0.49,
  }),
  brep_assemble_solids: fixture({
    parts: [link, { ...link, center: [4.5, 0, 0], axis: [0, -1, 0] }, { ...link, center: [9, 0, 0] }],
    minimumMm: 0.49,
  }),
  brep_move_with_clearance: {
    get validArgs() {
      return {
        moving: createBrepBox([-4, 0, 0], [-3, 1, 1]),
        fixed: createBrepBox([0, 0, 0], [1, 1, 1]),
        trajectory: {
          degree: 2,
          controlPoints: [
            [0, 0, 0],
            [4, 8, 0],
            [8, 0, 0],
          ],
          weights: [1, 0.75, 1],
          knots: [-2, -2, -2, 7, 7, 7],
        },
        minimumMm: 0.9,
      }
    },
    invalidArgs: {},
  },
  brep_turn_with_clearance: {
    get validArgs() {
      return {
        moving: createBrepBox([0, 0, 0], [3, 1, 1]),
        fixed: createBrepBox([5, 5, 0], [6, 6, 1]),
        axis: [0, 0, 1],
        angleDeg: 90,
        minimumMm: 0.9,
      }
    },
    invalidArgs: {},
  },
  nurbs_ruled_volume: fixture({ surface: lowerRoof, cap: upperRoof }),
  nurbs_ruled_stack: fixture({ surfaces: [4, 0, 3, 1].map(section) }),
  nurbs_ruled_partition: fixture({ surfaces: [section(0), section(1), section(0), section(2)] }),
  brep_make_ruled_solid: fixture({ surface: section(0), cap: section(1) }),
  brep_ruled_boolean: {
    get validArgs() {
      return { operands: [ruledModelCache.a, ruledModelCache.b], operation: 'difference' }
    },
    invalidArgs: {},
  },
  brep_ruled_partition_boolean: {
    get validArgs() {
      return { operands: [ruledModelCache.c, ruledModelCache.d], operation: 'union' }
    },
    invalidArgs: {},
  },
  brep_ruled_regions: fixture({
    surfaces: [saddle(0), saddle(3), circularTool()],
    rules: [
      { operation: 'between', first: 0, second: 1 },
      { operation: 'betweenBelow', first: 1, second: 2 },
      { operation: 'difference', first: 0, second: 1 },
    ],
  }),
  brep_ruled_slice: {
    get validArgs() {
      return { model: ruledModelCache.c, surface: saddle(3, true) }
    },
    invalidArgs: {},
  },
  brep_ruled_slice_regions: fixture({
    surfaces: [saddle(0), saddle(3), circularTool()],
    rules: [
      { operation: 'between', first: 0, second: 1 },
      { operation: 'betweenBelow', first: 1, second: 2 },
      { operation: 'difference', first: 0, second: 1 },
    ],
    surface: saddle(3 - 1 / 32),
  }),
  nurbs_reduce_revolved_surface: {
    get validArgs() {
      return { surface: reducibleCone(), toleranceMm: 1e-4 }
    },
    invalidArgs: {},
  },
  brep_thicken_surface: fixture({ surface: xySurface, thicknessMm: 0.5 }),
  brep_full_round: {
    get validArgs() {
      return { action: 'create', source: createBrepBox([0, 0, 0], [4, 8, 6]), faces: [5, 4, 3] }
    },
    invalidArgs: { action: 'create', faces: [0, 0, 1] },
  },
  brep_solid_boolean: fixture({
    first: { kind: 'sphere', center: [0, 0, 0], radius: 2 },
    second: { kind: 'sphere', center: [8, 0, 0], radius: 1 },
    operation: 'union',
  }),
  brep_make_box: fixture({ min: [0, 0, 0], max: [1, 1, 1] }, { min: [0, 0, 0], max: [0, 0, 0] }),
  brep_make_uv_sheet: fixture({ surface: xySurface, regions: [{ outer }] }),
  brep_route_face_pairs: fixture({ first: cuttingSheet, second: cuttingSheet }),
  brep_sample_loop: fixture({ model: cuttingSheet, face: 0, segments: 4 }),
  brep_partition_face: fixture({ model: cuttingSheet, face: 0, regions: halfRegions }),
  brep_merge_faces: fixture({ model: dividedSheet, faces: [0, 1] }),
  brep_sheet_boolean: fixture({ first: cuttingSheet, second: cuttingSheet, operation: 'sheetUnion' }),
  brep_validate_continuous: fixture({ model: cuttingSheet }),
  brep_repair_surface_seams: fixture({ model: cuttingSheet, extensionCapMm: 0.001, sewingToleranceMm: 0.01 }),
}
