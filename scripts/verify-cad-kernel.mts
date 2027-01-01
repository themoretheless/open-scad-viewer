import { checkCadHistory } from '../scripts/verify-cad-history.mts'
/** Exercise the actual candidate geometry ABI without publishing browser assets. */
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { encodeBinary, decodeBinary } from '../src/core/valueBinaryCodec.ts'
import { cadKernelFixtures, cuttingSheet, tangentCurve, xySurface } from '../tests/helpers/cadKernelFixtures.ts'

import { inputs } from '../src/mcp/cadKernel/schemas.ts'

type Wire = ReturnType<typeof JSON.parse>
const target = resolve('crates/target')
const native = resolve(target, 'debug', process.platform === 'win32' ? 'osv-cad-kernel.exe' : 'osv-cad-kernel')
const bytes = readFileSync(process.argv[2] ?? resolve(target, 'wasm32-unknown-unknown/release/geometry_wasm.wasm'))
type GeometryAbi = {
  memory: WebAssembly.Memory
  abi_alloc(n: number): number
  abi_free(p: number, n: number): void
  abi_request(op: number, p: number, n: number): bigint
}

async function instantiate(data: Buffer): Promise<GeometryAbi> {
  const module = await WebAssembly.compile(data)
  assert.deepEqual(WebAssembly.Module.imports(module), [])
  return (await WebAssembly.instantiate(module, {})).exports as unknown as GeometryAbi
}
const wasm = await instantiate(bytes)
// A second WASM path asks for exact comparisons before and after packaging.
const reference = process.argv[3] ? await instantiate(readFileSync(process.argv[3])) : null
function request(value: unknown, wasm: GeometryAbi): Wire {
  const data = encodeBinary(value)
  const ptr = wasm.abi_alloc(data.length)
  assert(ptr)
  try {
    new Uint8Array(wasm.memory.buffer, ptr, data.length).set(data)
    const packed = wasm.abi_request(0, ptr, data.length)
    const p = Number(packed & 0xffffffffn)
    const n = Number(packed >> 32n)
    assert(p && n > 0)
    try {
      return decodeBinary(new Uint8Array(wasm.memory.buffer, p, n))
    } finally {
      wasm.abi_free(p, n)
    }
  } finally {
    wasm.abi_free(ptr, data.length)
  }
}

const calls: string[] = []
let maxScaledError = 0
function compare(path: string, a: Wire, b: Wire) {
  if (typeof a === 'number' && typeof b === 'number') {
    const scaled = Math.abs(a - b) / Math.max(1, Math.abs(a), Math.abs(b))
    assert(Number.isFinite(scaled) && scaled <= 1e-13, `${path} ${a} versus ${b}`)
    maxScaledError = Math.max(maxScaledError, scaled)
  } else if (a && b && typeof a === 'object' && typeof b === 'object') {
    assert.equal(Array.isArray(a), Array.isArray(b), path)
    assert.deepEqual(Object.keys(a).sort(), Object.keys(b).sort(), path)
    for (const key of Object.keys(a)) compare(`${path}.${key}`, a[key], b[key])
  } else assert.deepEqual(a, b, path)
}

function run(op: string, args: object, success = true): Wire {
  const query = { op, ...args }
  const nativeReply = JSON.parse(
    execFileSync(native, {
      input: JSON.stringify(query),
      encoding: 'utf8',
      timeout: 60000,
      maxBuffer: 16 * 1024 * 1024,
    }),
  )
  const wasmReply = request(query, wasm)
  if (reference) assert.deepStrictEqual(wasmReply, request(query, reference), op)
  assert.equal(nativeReply.ok, success, `${op} ${JSON.stringify(nativeReply.error)}`)
  assert.equal(wasmReply.ok, success, `${op} ${JSON.stringify(wasmReply.error)}`)
  compare(op, nativeReply, wasmReply)
  calls.push(op)
  return wasmReply.value
}

checkCadHistory(run)
const plane = { normal: [0, 0, 1], offset: 0 }
const contact = run('brep_intersect_curve_plane', { curve: tangentCurve, plane })
assert.equal(contact.components[0].curve.multiplicity, 2)
assert(!contact.permitsTopologyChange)
const graph = {
  ...xySurface,
  degreeV: 2,
  knotsV: [0, 0, 0, 1, 1, 1],
  controlPoints: [0, 1].map(u => [
    [u, 0, 0],
    [u, 0.5, 1 + u],
    [u, 1, 0],
  ]),
  weights: [
    [1, 2, 1],
    [1, 2, 1],
  ],
}
const vertical = {
  ...xySurface,
  controlPoints: [0.25, 0.75].map(y => [
    [0.5, y, -1],
    [0.5, y, 2],
  ]),
}
const cut = run('brep_intersect_surface_surface', { first: graph, second: vertical })
assert.deepEqual(cut.unresolved, [])
assert.equal(cut.components.length, 1)
for (const trace of [cut.components[0].first, cut.components[0].second]) {
  run('brep_intersection_trace_curve', { trace })
  run('brep_intersection_trace_curve_segments', { trace })
  run('brep_intersection_trace_evaluate', { trace, fraction: 0.25 })
  run('brep_intersection_trace_evaluate', { trace, fraction: -1 }, false)
}
const chart = run('nurbs_affine_chart', {
  surface: vertical,
  points: [
    [1, 0.5, 0],
    [0.5, 1, 0],
  ],
})
assert.deepEqual(
  chart.projections.map((p: Wire) => p.inside),
  [true, false],
)
run('nurbs_extend_curve', { curve: tangentCurve, end: 'start', targetParameter: -0.125, continuity: 'c2' })
run('nurbs_extend_surface', { surface: graph, axis: 'v', end: 'stop', targetParameter: 1.01, continuity: 'c2' })
run('nurbs_extend_surface', { surface: graph, axis: 'u', end: 'start', lengthMm: 0.1, continuity: 'g2' })
const box = run('brep_make_box', { min: [0, 0, 0], max: [1, 1, 1] }).model
// Compare persistent identities, endpoints and material classifications.
for (const name of [
  'brep_make_primitive',
  'brep_solid_boolean',
  'brep_sheet_compound',
  'brep_free_edges',
  'brep_split_edge',
  'brep_sew_free_edges',
  'brep_close_gaps',
  'brep_fill_holes',
  'brep_check_faces',
  'subdivision_to_brep',
  'brep_verify_sewn_chain',
  'brep_qualify_closed',
  'brep_rebuild_material',
  'brep_classify_point',
  'brep_ray_material',
  'nurbs_analytic_section',
] as const) {
  const payload = inputs[name].parse(cadKernelFixtures[name].validArgs)
  const answer = run(name, payload)
  if (name === 'brep_classify_point') assert.equal(answer.location, 'inside')
  if (name === 'brep_ray_material') assert(answer.segmentLengthMm[0] <= 4 && answer.segmentLengthMm[1] >= 4)
  if (name === 'subdivision_to_brep') assert.deepEqual([answer.model.faces.length, answer.model.bodies.length], [6, 1])
  if (name === 'nurbs_analytic_section') assert.equal(answer.report.components.length, 4)
}
const partitionInput = inputs.brep_partition_face.parse(cadKernelFixtures.brep_partition_face.validArgs)
const partitioned = run('brep_partition_face', partitionInput)
const atlas = run('brep_route_face_pairs', { first: partitionInput.model, second: partitioned.model })
assert.equal(atlas.coincident.length, 2)
const restored = run('brep_merge_faces', inputs.brep_merge_faces.parse({ model: partitioned.model, faces: [1, 0] }))
assert.deepEqual(restored.merges[0].parents.slice().sort(), partitioned.children.slice().sort())
assert.equal(restored.model.faces.length, 1)
assert.equal(restored.removedEdges.length, 1)
assert.equal(restored.proof.mode, 'exact')

const cylinderStock = { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], heights: [0, 6], radius: 4 }
const cylinderBore = { ...cylinderStock, origin: [1.25, -0.5, 0], heights: [2, 6], radius: 1 }
const blind = run('brep_solid_boolean', {
  first: cylinderStock,
  second: cylinderBore,
  operation: 'difference',
  maxToleranceMm: 1e-6,
})
const blindMass = run('brep_validate_continuous', {
  model: blind.model,
  massProperties: true,
  maxCells: 100000,
  tolerance: 1e-6,
}).massProperties
assert(Math.abs(blindMass.signedVolumeMm3 - 92 * Math.PI) < 1e-5)

const walls = {
  first: { ...cylinderStock, radius: 2, heights: [0, 16] },
  second: {
    kind: 'frustum',
    origin: [0.3, 0.12 + 0.96 * 8, 8.13 - 0.28 * 8],
    axis: [0, -0.96, 0.28],
    height: 16,
    bottomRadius: 1.45,
    topRadius: 0.95,
  },
}
const exceeded = run('brep_intersect_revolution_walls', { ...walls, options: { maxBoxes: 128 } })
assert.equal(exceeded.coverage, 'incomplete')
assert.equal(exceeded.unresolved[0].reason, 'budget_exceeded')
assert.equal(exceeded.components.length, 0)
const loops = run('brep_intersect_revolution_walls', { ...walls, options: { maxBoxes: 8192, distanceTolerance: 1e-7 } })
assert.equal(loops.coverage, 'numerically_resolved')
assert.equal(loops.permitsTopologyChange, false)
assert.equal(loops.components.length, 2)
for (const loop of loops.components) {
  assert(loop.firstUv.length >= 2 && loop.secondUv.length >= 2)
  assert(loop.distanceBound <= 1e-7 && loop.liftDeviation <= 1e-6)
}

const rings = run('nurbs_analytic_section', {
  first: { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 3], major: 3, minor: 1 },
  second: { kind: 'torus', center: [7, 0, 0], axis: [0, 0, -2], major: 3, minor: 1 },
  samples: [
    [0, 0],
    [0.25, 0],
    [0.5, 0],
    [1, 0],
  ],
})
assert.equal(rings.report.coverage, 'complete')
assert(rings.report.components.some((c: Wire) => c.kind === 'revolutionArc'))
const gapped = structuredClone(box)
gapped.vertices[gapped.edges[0].vertices[0]].point[0] += 2 * box.toleranceMm
const inspectInput = { model: gapped, maxCells: 100000, maxDefects: 4096 }
const defects = run('brep_inspect_defects', inspectInput)
assert(defects.report.defects.some((d: Wire) => d.kind === 'gapEdges'))
const snap = {
  ...inspectInput,
  userCapMm: 3 * box.toleranceMm,
  cumulativeCapMm: 100 * box.toleranceMm,
  maxCandidates: 64,
}
run('brep_sew', { ...snap, userCapMm: box.toleranceMm }, false)
const sewn = run('brep_sew', snap)
assert(sewn.complete && sewn.changed)
assert.deepEqual(sewn.model.vertices, box.vertices)
assert.equal(run('brep_sew', { ...snap, model: sewn.model }).changed, false)
const sheet = run('brep_make_uv_sheet', {
  surface: xySurface,
  regions: [
    {
      outer: [
        [0, 0],
        [1, 0],
        [1, 1],
        [0, 1],
      ],
      holes: [],
    },
  ],
  reversed: false,
  toleranceMm: 1e-7,
}).model
const trimmed = run('brep_sheet_boolean', { first: box, second: sheet, operation: 'trimSolidBySheet' }).model
const valid = run('brep_validate_continuous', {
  model: trimmed,
  maxCells: 100000,
  massProperties: true,
  tolerance: 1e-9,
})
assert(Math.abs(valid.massProperties.signedVolumeMm3 - 0.25) < 1e-12)
const gap = structuredClone(cuttingSheet)
const surface = gap.faces[0].surface
const stop = 1 - 1e-7
surface.knotsU = [0, 0, stop, stop]
surface.controlPoints[1] = [
  [stop, 0, 0.25],
  [stop, 1, 0.25],
]
const repair = { model: gap, maxCandidates: 8, maxCells: 100000, samplesPerUse: 17, sewingToleranceMm: 1e-6 }
run('brep_repair_surface_seams', { ...repair, extensionCapMm: 1e-8 }, false)
const healed = run('brep_repair_surface_seams', { ...repair, extensionCapMm: 1e-6 })
assert.equal(healed.report.conversions.length, 1)
run('brep_validate_continuous', { model: healed.model, maxCells: 100000, massProperties: false })
const work = { maxCells: 100000, maxExactWork: 1000000 }
const axes = run('nurbs_compare_surfaces', {
  first: xySurface,
  second: { ...xySurface, knotsU: [-3, -3, 5, 5], controlPoints: [...xySurface.controlPoints].reverse() },
  firstPoints: [[0.25, 0.5]],
  secondPoints: [[-1, 0.5]],
  ...work,
})
assert.equal(axes.mapping.reverseU, true)
assert.deepEqual(axes.firstToSecond, [[3, 0.5]])
const onChart = {
  surface: xySurface,
  pcurve: cuttingSheet.loops[0].coedges[0].pcurve,
  ...work,
  toleranceMm: 1e-9,
  allowTolerance: false,
}
const lifted = run('nurbs_lift_pcurve', onChart)
assert.equal(lifted.status, 'exact')
assert.equal(
  run('nurbs_verify_edge', { ...onChart, curve: lifted.pieces[0], reversed: false }).status,
  'withinTolerance',
)
assert.equal(run('nurbs_verify_edge', { ...onChart, curve: lifted.pieces[0], reversed: true }).status, 'mismatch')
function quadratic(z: (i: number, j: number) => number) {
  const k = [0, 0, 0, 1, 1, 1]
  return {
    degreeU: 2,
    degreeV: 2,
    knotsU: k,
    knotsV: k,
    weights: Array.from({ length: 3 }, () => [1, 1, 1]),
    controlPoints: [0, 1, 2].map(i => [0, 1, 2].map(j => [i / 2, j / 2, z(i, j)])),
  }
}
const touch = run('brep_make_graph_solid', {
  roof: quadratic((i, j) => 0.25 - (i === 2 ? 0.0625 : 0) - (j === 2 ? 0.0625 : 0)),
  floorMm: 0,
  toleranceMm: 1e-7,
})
const pointContact = run('brep_support_contact', {
  first: sheet,
  second: touch.model,
  normal: [0, 0, 1],
  maxWork: 100000,
})
assert.equal(pointContact.components[0].multiplicity, 2)
assert.equal(pointContact.permitsTopologyChange, false)
const strips = quadratic(i => (i === 1 ? -1 : 1))
const partition = run('nurbs_partition_surface', {
  surface: strips,
  plane: { ...plane, offset: 0.25 },
  ...work,
  distanceTolerance: 1e-9,
  parameterTolerance: 1e-12,
})
assert.equal(partition.u.roots.length, 2)
const curveCrossings = run('brep_intersect_curve_surface', {
  curve: {
    degree: 1,
    knots: [10, 10, 17, 17],
    controlPoints: [
      [0, 0.5, 0.25],
      [1, 0.5, 0.75],
    ],
    weights: [1, 1],
  },
  surface: quadratic((i, j) => (i === 1 ? -1 : 1) + (i * j) / 4),
})
assert.equal(curveCrossings.components.length, 2)
const tangent = run('brep_intersect_surface_surface', {
  first: quadratic((i, j) => (i * j) / 4),
  second: quadratic((i, j) => (i * j) / 4 + [1, -2, 4][i]),
})
assert.equal(tangent.components[0].first.multiplicity, 2)
const makeSheet = (surface: Wire, reversed = false) =>
  run('brep_make_uv_sheet', {
    surface,
    reversed,
    toleranceMm: 1e-7,
    regions: [
      {
        outer: [
          [0, 0],
          [1, 0],
          [1, 1],
          [0, 1],
        ],
        holes: [],
      },
    ],
  }).model
const tool = run('brep_make_box', { min: [-1, -1, 0.25], max: [2, 2, 2] }).model
const split = run('brep_sheet_boolean', { first: makeSheet(strips), second: tool, operation: 'splitSheetBySolid' })
assert.deepEqual([split.inside.faces.length, split.outside.faces.length, split.curves.length], [2, 1, 2])
const offsetSheet = makeSheet({
  ...xySurface,
  controlPoints: xySurface.controlPoints.map(row => row.map(([x, y, z]) => [x + 0.5, y, z])),
})
const merged = run('brep_sheet_boolean', { first: sheet, second: offsetSheet, operation: 'sheetUnion' }).model
assert.equal(merged.faces.length, 1)
assert.deepEqual(merged.faces[0].surface.knotsU, [0, 0, 1.5, 1.5])
const cap = quadratic((i, j) => 0.25 + (i * j) / 16)
const restricted = run('nurbs_restrict_surface', {
  surface: cap,
  domain: [0.25, 0.75, 0.125, 1],
  toleranceMm: 0,
  ...work,
})
assert.equal(restricted.exact, true)
assert.deepEqual(restricted.surface.knotsU, [0.25, 0.25, 0.25, 0.75, 0.75, 0.75])
for (const reversed of [false, true]) {
  const sheet = makeSheet(cap, reversed)
  const cut = run('brep_sheet_boolean', { first: box, second: sheet, operation: 'trimSolidBySheet' }).model
  const properties = run('brep_validate_continuous', {
    model: cut,
    maxCells: 100000,
    massProperties: true,
    tolerance: 1e-9,
  })
  assert(Math.abs(properties.massProperties.signedVolumeMm3 - (reversed ? 11 : 5) / 16) < 1e-9)
}
const k = [0.25, -0.25, 0.25]
const paraboloid = quadratic((i, j) => 0.25 + (i * j) / 16 + k[i] + k[j] - 0.0625)
const graphSection = run('nurbs_graph_section', {
  first: paraboloid,
  second: cap,
  toleranceMm: 1e-8,
  parameterTolerance: 1e-10,
  maxCurveWork: 1_000_000,
  maxClassificationWork: 4096,
})
assert.equal(graphSection.kind, 'closedEllipse')
assert.equal(graphSection.branches[0].closed, true)
assert.deepEqual(graphSection.branches[0].edges, [0, 1, 2, 3])
const conics = run('brep_intersect_surface_surface', { first: paraboloid, second: cap })
assert.equal(conics.components.length, 4)
assert.equal(conics.unresolved.length, 0)

const upper = quadratic((i, j) => 2 + (i * j) / 16)
const lower = quadratic((i, j) => 1 + (i * j) / 16)
const saddleRoof = quadratic((i, j) => 2 + (i * j) / 16 + (i * j) / 4 - 0.25)
const open = run('nurbs_graph_section', {
  first: saddleRoof,
  second: upper,
  toleranceMm: 1e-8,
  parameterTolerance: 1e-10,
  maxClassificationWork: 4096,
  maxCurveWork: 1000000,
})
assert.equal(open.kind, 'openConic')
assert.equal(open.branches.length, 1)
assert.equal(open.branches[0].closed, false)
assert(open.edges.every((e: Wire) => e.pcurves[0].degree === 2))
const graphLimits = { maxCells: 4096, maxDepth: 24 }
run('nurbs_graph_clearance', { lower, upper, clearanceMm: 0.75, ...graphLimits })
run('nurbs_graph_clearance', { lower, upper, clearanceMm: 1.01, ...graphLimits }, false)
const firstColumn = run('brep_make_graph_solid', { roof: upper, floorMm: 0, toleranceMm: 1e-7 }).model
const hyperbolic = run('brep_graph_boolean', {
  first: { roof: saddleRoof, floorMm: 0, toleranceMm: 1e-7 },
  second: firstColumn,
  operation: 'difference',
})
const measured = run('brep_mass_bounds', { model: hyperbolic.model, relativeWidth: 1e-7, maxCells: 4096 })
const analytic = 3 / 64 + Math.log(4) / 32
assert(measured.signedVolumeMm3.lower <= analytic && analytic <= measured.signedVolumeMm3.upper)
const secondColumn = { roof: lower, floorMm: 0.25, toleranceMm: 1e-7 }
const twoBodies = run('brep_graph_boolean', { first: firstColumn, second: secondColumn, operation: 'difference' }).model
assert.equal(twoBodies.bodies.length, 2)
const mass = run('brep_validate_continuous', {
  model: twoBodies,
  massProperties: true,
  tolerance: 1e-8,
  maxCells: 100000,
})
assert(Math.abs(mass.massProperties.signedVolumeMm3 - 1.25) < 1e-9)
const integrals = run('nurbs_trimmed_moments', {
  surface: xySurface,
  loops: [cuttingSheet.loops[0].coedges.map(c => c.pcurve)],
  origin: [0, 0, 0.25],
  reversed: false,
  absoluteWidths: [1e-9, 1e-9, 1e-9, 1e-9],
  maxCells: 128,
})
assert(integrals.withinTolerance && integrals.areaMm2[0] <= 1 && 1 <= integrals.areaMm2[1])
assert(integrals.signedVolumeFluxMm3[0] <= 0 && integrals.signedVolumeFluxMm3[1] >= 0)
const diagonal = { roof: quadratic((i, j) => 1 + (i + j) / 2 + (i * j) / 16), floorMm: 0, toleranceMm: 1e-7 }
const wedge = run('brep_graph_boolean', { first: diagonal, second: firstColumn, operation: 'difference' })
const part = run('brep_extract_body', { model: wedge.model, bodyIndex: 0 })
const bounded = run('brep_mass_bounds', { model: part.model, relativeWidth: 1e-7, maxCells: 4096 })
assert(bounded.withinTolerance && bounded.audit.ok)
assert(bounded.signedVolumeMm3.lower <= 1 / 6 && bounded.signedVolumeMm3.upper >= 1 / 6)
assert(bounded.centroid[0].lower <= 0.75 && bounded.centroid[0].upper >= 0.75)
run('brep_extract_body', { model: wedge.model, bodyIndex: 1 }, false)
for (const format of ['step', 'iges']) {
  const extra = format === 'iges' ? ['ft', 'mi', 'km', 'mil', 'um', 'uin'] : []
  for (const units of ['mm', 'cm', 'm', 'in', ...extra]) {
    const options = { format, maxCells: 100000 }
    const file = run('brep_exchange_export', { ...options, model: box, units, sharePoints: format === 'step' })
    const restored = run('brep_exchange_import', { ...options, text: file.text })
    assert(restored.report.identity.preserved)
    assert.equal(restored.model.faces.length, 6)
  }
  run('brep_exchange_import', { format, text: 'incomplete', maxCells: 100000 }, false)
}
const occurrences = [0, 76.2].map(x => ({
  definition: 0,
  transform: [
    [1, 0, 0, x],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ],
}))
const sharedFile = run('brep_export_step_assembly', { definitions: [box], occurrences, units: 'in', maxCells: 100000 })
const shared = run('brep_import_step_assembly', { text: sharedFile.text, maxCells: 100000 })
assert.equal(shared.definitions.length, 1)
assert(Math.abs(shared.occurrences[1].transform[0][3] - 76.2) < 1e-12)
console.log(
  JSON.stringify(
    {
      sha256: createHash('sha256').update(bytes).digest('hex'),
      calls: calls.length,
      operations: [...new Set(calls)],
      maxScaledError,
    },
    null,
    2,
  ),
)
