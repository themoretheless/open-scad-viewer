import assert from 'node:assert/strict'
import { checkDirect } from './verify-cad-direct.mts'
import { readFileSync } from 'node:fs'

type Query = (op: string, args: object, success?: boolean) => ReturnType<typeof JSON.parse>

/** All inputs come from the preceding ABI response, including persistent IDs and exact history. */
export function checkCadHistory(run: Query) {
  checkQuadraticContacts(run)
  checkColumnCuts(run)
  checkBoundedSheet(run)
  checkTriangulations(run)
  checkPmi(run)
  checkRidgeCorner(run)
  checkChords(run)
  checkBore(run)
  checkDirect(run)
  const { model: source } = run('brep_make_box', { min: [0, 0, 0], max: [4, 8, 6] })
  checkShells(run, source)
  checkNormalsAndLoop(run, source)
  const plane = run('nurbs_recognize_surface', { surface: source.faces[0].surface, toleranceMm: 1e-7 })
  assert.equal(plane.carrier.kind, 'plane')
  assert.equal(plane.withinTolerance, true)
  assert.equal(plane.permitsTopologyChange, false)

  const root = run('brep_full_round', { action: 'create', source, faces: [5, 4, 3] })
  const revised = run('brep_full_round', {
    action: 'reselect',
    history: root.document,
    faceIds: [3, 2, 5].map(i => source.topologyIds.faces[i]),
  })
  const undo = run('brep_full_round', { action: 'undo', history: revised.document })
  assert.equal(undo.cursor, 0)
  assert.equal(undo.revisionCount, 2)
  const matrix = [
    [0, 1, 0, 10],
    [-1, 0, 0, 3],
    [0, 0, 1, 7],
    [0, 0, 0, 1],
  ]
  const moved = run('brep_full_round', { action: 'place', history: undo.document, matrix })
  assert.equal(moved.cursor, 0)
  assert.deepEqual(moved.selectedSourceFaceIds, undo.selectedSourceFaceIds)
  assert.deepEqual(moved.document.revisions[0].artifact.source.vertices[0].point, [10, 3, 7])
  const future = run('brep_full_round', { action: 'redo', history: moved.document })
  assert.deepEqual(future.selectedSourceFaceIds, revised.selectedSourceFaceIds)
  assert.deepEqual(future.document.revisions[1].artifact.source.vertices[0].point, [10, 3, 7])
  run(
    'brep_full_round',
    {
      action: 'place',
      history: undo.document,
      matrix: [
        [1, 0, 0, 0],
        [0, 2, 0, 0],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ],
    },
    false,
  )
  const replay = run('brep_full_round', { action: 'redo', history: undo.document })
  assert.deepEqual(replay.document, revised.document)
  const branch = run('brep_full_round', { action: 'branch', history: undo.document })
  assert.deepEqual(branch.document, root.document)
  const copy = run('brep_full_round', { action: 'exchange', history: branch.document, maxCells: 100000 })
  assert.equal(copy.model.faces.length, 7)
  assert.equal(copy.permitsTopologyChange, false)
  assert(copy.supportErrorUpperMm >= 0 && copy.supportErrorUpperMm <= copy.model.toleranceMm / 4)
  const exchange = { format: 'step', maxCells: 100000 }
  const saved = run('brep_exchange_export', { ...exchange, model: copy.model, units: 'in', sharePoints: true })
  const restored = run('brep_exchange_import', { ...exchange, text: saved.text })
  assert.deepEqual(restored.model.topologyIds.faces, copy.model.topologyIds.faces)
  run('brep_full_round', { action: 'exchange', history: { ...root.document, cursor: 5 }, maxCells: 100000 }, false)

  const knots = [0, 0, 1, 1]
  const column = (z: number, floorMm: number) => ({
    floorMm,
    toleranceMm: 1e-7,
    roof: {
      degreeU: 1,
      degreeV: 1,
      knotsU: knots,
      knotsV: knots,
      controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, z + (x * y) / 4])),
      weights: [
        [1, 1],
        [1, 1],
      ],
    },
  })
  const graph = { first: column(2, 0), second: column(3, 1), operation: 'xor' }
  const xor = run('brep_graph_boolean', graph)
  assert.equal(xor.model.bodies.length, 2)
  const { snapshot } = run('brep_graph_snapshot', { action: 'capture', ...graph })
  assert.deepEqual(snapshot.model, xor.model)
  const again = run('brep_graph_snapshot', { action: 'restore', snapshot })
  assert.deepEqual(again.snapshot, snapshot)
  const tampered = structuredClone(snapshot)
  tampered.model.topologyIds.faces.reverse()
  run('brep_graph_snapshot', { action: 'restore', snapshot: tampered }, false)

  const first = { kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 4, minor: 1 }
  const second = run('brep_make_box', { min: [0, 0, 0], max: [10, 10, 10] }).model
  const material = { massProperties: true, maxCells: 1000000, tolerance: 1e-6 }
  for (const [operation, expected] of [
    ['union', 1000 + 7 * Math.PI ** 2],
    ['xor', 1000 + 6 * Math.PI ** 2],
  ] as const) {
    const { model } = run('brep_solid_boolean', { first, second, operation })
    const { massProperties } = run('brep_validate_continuous', { model, ...material })
    assert(Math.abs(massProperties.signedVolumeMm3 - expected) < 1e-6)
  }
}

function checkShells(run: Query, model: object) {
  const options = { thicknessMm: 0.5, maxCells: 100000 }
  const request = { ...options, model, direction: 'inward', openings: [0, 2] }
  const r = run('brep_miter_shell', request)
  assert.ok(r.audit.ok && r.namingComplete && r.model.shells[0].closed)
  assert.equal(r.certificate.capability, 'miter-shell/1')
  run('brep_miter_shell', { ...request, openings: [0, 0] }, false)
  const torus = { kind: 'torus', center: [2, 3, 4], axis: [0, 0, 1], major: 5, minor: 2 }
  const ring = run('brep_miter_shell', { ...request, openings: [], model: torus, direction: 'outward' })
  assert.equal(ring.model.bodies[0].innerShells.length, 1)
  const knots = [0, 0, 1, 1]
  const surface = {
    degreeU: 1,
    degreeV: 1,
    knotsU: knots,
    knotsV: knots,
    weights: [
      [1, 1],
      [1, 1],
    ],
    controlPoints: [
      [
        [0, 0, 0],
        [0, 2, 0],
      ],
      [
        [4, 0, 0],
        [4, 2, 0],
      ],
    ],
  }
  const patch = { ...options, surface, cap: null, normalToleranceMm: 1e-6, toleranceMm: 1e-6, maxExactWork: 1000000 }
  const skin = run('brep_thicken_surface', patch)
  assert.equal(skin.model.faces.length, 6)
  assert.ok(skin.agreementComplete && skin.roundingInclusiveThicknessCertified && !skin.solidGeometryCertified)
  const solid = run('brep_thicken_surface', { ...patch, requireSolid: true })
  assert.equal(solid.stop, 'ConstructedCertifiedSolid')
  assert.ok(solid.solidGeometryCertified && solid.volumeEmbedding.orientation === 1)
  assert.deepEqual(solid.model, skin.model)
  const volume = { surface, cap: solid.model.faces[1].surface, maxCells: 100000 }
  assert.deepEqual(run('nurbs_ruled_volume', volume), solid.volumeEmbedding)
  assert.equal(run('nurbs_ruled_volume', { ...volume, cap: surface }).orientation, null)
  run('brep_thicken_surface', { ...patch, requireSolid: true, normalToleranceMm: null }, false)
  const wrong = run('brep_thicken_surface', { ...patch, cap: surface })
  assert.equal(wrong.model, null)
  assert.equal(wrong.stop, 'NormalOffsetExceedsTolerance')
  const sampled = run('brep_thicken_surface', { ...patch, normalToleranceMm: null })
  assert.equal(sampled.stop, 'ConstructedSampledThickness')
  assert.equal(sampled.roundingInclusiveThicknessCertified, false)
}

function checkQuadraticContacts(run: Query) {
  const plane = { normal: [0, 0, 1], offset: 0 }
  const knotsV = [0, 0, 0, 1, 1, 1]
  const controlPoints = [1, -2, 4].map((x, i) => [4, -6, 9].map((y, j) => [i / 2, j / 2, x + y]))
  const surface = { degreeU: 2, degreeV: 2, knotsU: knotsV, knotsV, controlPoints, weights: Array(3).fill([1, 1, 1]) }
  const op = 'nurbs_quadratic_contacts'
  const point = run(op, { surface, plane })
  assert.equal(point.status, 'resolved')
  assert.equal(point.permitsTopologyChange, false)
  assert.equal(point.points.length, 1)
  assert.equal(point.points[0].multiplicity, 2)
  assert.deepEqual(point.points[0].first, [1 / 3, 2 / 5])
  assert.deepEqual(run(op, { surface, plane, options: { maxBoxes: 1 } }), {
    status: 'unresolved',
    permitsTopologyChange: false,
  })
  run(op, { surface, plane, second: surface }, false)
  const second = { ...surface, controlPoints: controlPoints.map(row => row.map(([x, y]) => [x, y, x * y])) }
  const curved = {
    ...surface,
    controlPoints: controlPoints.map((row, i) =>
      row.map(([x, y], j) => [
        x,
        y,
        x * y +
          [
            [0, 0, 1],
            [0, -0.5, 1],
            [1, -1, 1],
          ][i][j],
      ]),
    ),
  }
  const arc = run(op, { surface: curved, second })
  assert.equal(arc.branches.length, 1)
  assert.equal(arc.branches[0].multiplicity, 2)
  assert.deepEqual(arc.branches[0].first, arc.branches[0].second)
  assert(arc.branches[0].imageErrorUpper <= 1e-9)
  const oval = {
    ...surface,
    controlPoints: controlPoints.map((row, i) =>
      row.map(([x, y], j) => [x, y, [0, -0.5, 0][i] + [0.25, -0.25, 0.25][j]]),
    ),
  }
  const turns = run(op, { surface: oval, plane })
  assert.equal(turns.branches.length, 2)
  assert.equal(turns.points.length, 0)
  for (const arc of turns.branches) {
    assert.equal(arc.multiplicity, 1)
    assert(arc.uvErrorUpper <= 1e-10 && arc.imageErrorUpper <= 1e-9)
    assert(arc.first.controlPoints.length > arc.first.degree + 1)
  }
  const [a, b] = turns.branches.map((arc: { first: { controlPoints: number[][] } }) => arc.first.controlPoints)
  assert.deepEqual(a[0], b[0])
  assert.deepEqual(a.at(-1), b.at(-1))
  assert.equal(run(op, { surface: oval, plane, options: { maxBoxes: turns.boxesVisited - 1 } }).status, 'unresolved')
  const section = run('brep_intersect_surface_surface', { first: curved, second })
  assert.equal(section.components.length, 1)
  assert.equal(section.components[0].first.multiplicity, 2)
  assert.equal(section.unresolved.length, 0)
}

function checkColumnCuts(run: Query) {
  function column(from: number, to: number, floorMm: number, top: number, scale: number) {
    const k = [0, 0, 0, 1, 1, 1]
    const grid = [from, (from + to) / 2, to]
    return {
      toleranceMm: 1e-7,
      floorMm,
      roof: {
        degreeU: 2,
        degreeV: 2,
        knotsU: k,
        knotsV: k,
        weights: Array(3).fill([1, 1, 1]),
        controlPoints: grid.map(x => grid.map(y => [x, y, top + x * y * scale])),
      },
    }
  }
  const first = column(0, 4, 0, 4, 1 / 16)
  for (const [base, top, expected] of [
    [1, 2, 62],
    [-1, 6, 51],
    [2, 6, 59],
  ]) {
    const second = column(1, 3, base, top, 1 / 8)
    const { snapshot } = run('brep_graph_snapshot', { action: 'capture', first, second, operation: 'difference' })
    const { model } = snapshot
    const restored = run('brep_graph_snapshot', { action: 'restore', snapshot })
    assert.deepEqual(restored.snapshot, snapshot)
    assert.equal(model.bodies.length, 1)
    assert.equal(model.shells.length, base === 1 ? 2 : 1)
    const options = { format: 'step', maxCells: 100000 }
    const file = run('brep_exchange_export', { ...options, model, units: 'mm', sharePoints: true })
    const read = run('brep_exchange_import', { ...options, text: file.text })
    assert(read.report.identity.preserved)
    assert.deepEqual([...read.model.topologyIds.faces].sort(), [...model.topologyIds.faces].sort())
    const measure = run('brep_mass_bounds', { model: read.model, relativeWidth: 1e-7, maxCells: 4096 })
    assert(measure.withinTolerance && measure.audit.ok)
    assert(measure.signedVolumeMm3.lower <= expected && expected <= measure.signedVolumeMm3.upper)
  }
}

function checkBoundedSheet(run: Query) {
  const text = readFileSync('crates/cad-step/tests/fixtures/bounded-surface-ap242.step', 'utf8')
  const args = { format: 'step', maxCells: 100000 }
  const { model } = run('brep_exchange_import', { ...args, text })
  assert.equal(model.bodies.length, 0)
  assert.equal(model.edges.length, 8)
  assert.equal(model.faces[0].holes.length, 1)
  const saved = run('brep_exchange_export', { ...args, model, sharePoints: true, units: 'in' })
  const back = run('brep_exchange_import', { ...args, text: saved.text })
  assert(back.report.identity.preserved)
  assert.deepEqual(back.model.topologyIds, model.topologyIds)
  run('brep_exchange_import', { ...args, text: text.replace('.F.,#20', '.T.,#20') }, false)
}

function checkTriangulations(run: Query) {
  const text = readFileSync('crates/cad-step/tests/fixtures/tessellated-ap242.step', 'utf8')
  const read = (text: string) => run('brep_nurbs_import_step_lod0', { text }).lod0Shells
  const groups = read(text)
  assert.equal(groups.length, 4)
  assert.deepEqual(groups[0].mesh.indices, [0, 1, 2, 2, 1, 3, 4, 6, 5])
  assert.deepEqual(groups[0].bounds.max, [10, 10, 10])
  assert.deepEqual(groups[2].faces[0].normals[3], [0, -1, 0])
  for (const shell of groups) {
    const replica = run('brep_nurbs_export_step_lod0', { text, shellEntityId: shell.shellEntityId })
    assert(replica.displayOnly)
    const [back] = read(replica.text)
    assert.deepEqual(back.mesh, shell.mesh)
    assert.equal(back.sourceKind, shell.sourceKind)
    assert.equal(back.declaredTolerance, 0.125)
    const report = run('brep_nurbs_step_lod0_hausdorff_estimate', { exactMesh: shell.mesh, lod0Mesh: back.mesh })
    assert(!report.certified && report.max <= 1e-12)
  }
  run('brep_nurbs_export_step_lod0', { text, shellEntityId: 3 }, false)
  run('brep_nurbs_import_step_lod0', { text: text.replace('(4,1,3,2)', '(4,1,3,8)') }, false)
}

function checkNormalsAndLoop(run: Query, source: ReturnType<typeof JSON.parse>) {
  const s = structuredClone(source.faces[0].surface)
  const inspect = (surface: object) => run('nurbs_normal_margin', { surface, maxCells: 128 })
  const first = inspect(s)
  assert.equal(first.status, 'regular')
  assert(first.lowerBound > 0)
  assert.equal(first.permitsTopologyChange, false)
  s.controlPoints[0][1] = s.controlPoints[0][0]
  const pole = inspect(s)
  assert.equal(pole.status, 'regular-away-from-poles')
  assert.equal(pole.lowerBound, 0)
  assert(pole.reducedLowerBound > 0)
  s.controlPoints[1][1] = s.controlPoints[1][0]
  const unresolved = inspect(s)
  assert.equal(unresolved.status, 'unresolved')
  assert.equal(unresolved.reducedLowerBound, null)
  run('nurbs_normal_margin', { surface: s, maxCells: 0 }, false)
  const args = { model: source, face: 0, segments: 8 }
  const l = run('brep_sample_loop', args)
  assert.equal(l.loopId, source.topologyIds.loops[source.faces[0].outer])
  assert.equal(l.uses.length, 4)
  assert(l.maxSampleGapMm < 1e-10)
  assert.equal(l.sampledOnly, true)
  for (const use of l.uses) {
    assert.equal(use.uv.length, 9)
    assert.deepEqual(use.edgePointsMm, use.liftedPointsMm)
  }
  run('brep_sample_loop', { ...args, loopIndex: source.faces[1].outer }, false)
}

function checkPmi(run: Query) {
  const text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
  const op = 'brep_step_pmi'
  const { report: plain } = run(op, { action: 'read', text })
  assert.equal(plain.status, 'empty')
  const [base, faceId] = plain.faceIds.slice(-2)
  const flat = { faceId, kind: 'FLATNESS_TOLERANCE', name: 'Плоскость', magnitudeMm: 0.025, datums: [] }
  const parallel = {
    faceId,
    kind: 'PARALLELISM_TOLERANCE',
    name: 'g',
    magnitudeMm: 0.05,
    datums: [{ label: 'A', faceId: base }],
  }
  const added = run(op, { action: 'annotate', text, tolerances: [flat, parallel] })
  const { pmi } = added.report
  assert.equal(pmi.tolerances[0].name, flat.name)
  assert.equal(pmi.tolerances[1].datumReferences[0].datums[0].faceId, base)
  // Keep the part in millimetres but make the writer's last length unit
  // (the one attached to the measures) metres, as seen in external data.
  const unit = 'SI_UNIT(.MILLI.,.METRE.)'
  const at = added.text.lastIndexOf(unit)
  assert(at > 0)
  const changed = added.text.slice(0, at) + 'SI_UNIT($,.METRE.)' + added.text.slice(at + unit.length)
  const converted = run(op, { action: 'read', text: changed }).report.pmi
  assert.equal(converted.tolerances[0].magnitude, 25)
  assert(converted.diagnostics.some(d => d.kind === 'ToleranceUnitDiffers'))
  const layouts = [...pmi.tolerances, ...pmi.datumFeatures].map(({ entity }, i) => ({
    entity,
    anchorMm: [15, 7, i < 2 ? 26 : 0],
    frameOriginMm: [33, 6 * i, 26],
  }))
  const placed = run(op, { action: 'presentation', text: added.text, layouts, heightMm: 1 })
  assert.ok(placed.report.pmi.presentationPolylines.length > 10)
  assert.deepEqual(run(op, { action: 'read', text: placed.text }).report, placed.report)
  run(op, { action: 'annotate', text, tolerances: [{ ...flat, datums: parallel.datums }] }, false)
  run(op, { action: 'presentation', text: added.text, layouts: [layouts[1], layouts[1]], heightMm: 1 }, false)
  const twoFaces = added.text.replace('#10,#499)', '#10,(#499,#490))')
  const { report: both } = run(op, { action: 'read', text: twoFaces })
  assert.deepEqual(both.faceIds, plain.faceIds)
  // A requirement on two faces keeps both of them.
  assert.equal(both.error, null)
  assert.equal(both.pmi.tolerances[0].faceIds.length, 2)
}

function checkRidgeCorner(run: Query) {
  const op = 'brep_ridge_corner'
  const stock = {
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
  const { model: source, report: empty } = run(op, { action: 'stock', stock })
  assert.equal(empty, null)
  const plan = { radiiMm: [7, 1, 8, 0.75], transitionMm: [3, 8], trimToWalls: true }
  const input = { stock, source, plan }
  run(op, { ...input, action: 'round', plan: { ...plan, trimToWalls: false } }, false)
  const { model, report } = run(op, { ...input, action: 'round' })
  const created = run('brep_feature_history', { action: 'create', kind: 'ridge', stock, plan })
  assert.deepEqual(created.model, model)
  assert.deepEqual(created.report, report)
  assert.deepEqual(report.clippedEnds, [0, 2])
  assert.equal(report.originalVolumeMm3, 5760)
  assert.equal(model.faces.length, report.roofFaces + 5)
  assert(report.maxPositionGapMm < stock.toleranceMm)
  assert(report.maxHessianGapPerMm < 1e-5)
  assert.deepEqual(
    report.arms.map(a => a.requestedRadiusMm),
    plan.radiiMm,
  )
  assert.deepEqual(run(op, { ...input, action: 'verify', model }).model, model)
  run(op, { action: 'round', source: model, stock, plan }, false)
  const exchange = { format: 'step', maxCells: 1000000 }
  const file = run('brep_exchange_export', { ...exchange, model, units: 'mm', sharePoints: true })
  const back = run('brep_exchange_import', { ...exchange, text: file.text }).model
  assert.deepEqual(back.topologyIds, model.topologyIds)
  assert.equal(back.shells.length, 1)
  assert(back.shells[0].closed)
}

function checkBore(run: Query) {
  const source = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 }
  const ends = [
    { kind: 'round', radiusMm: 0.4 },
    { kind: 'chamfer', widthMm: 0.8, depthMm: 0.5 },
  ]
  const channel = { radiiMm: [8, 10], zMm: [1, 9] }
  const op = 'brep_finish_bore'
  const plan = { model: source, boreRadiusMm: 6, cutHeightMm: 10, ends, channel }
  const { model, report } = run(op, plan)
  assert.equal(report.resultFaces, 28)
  assert.equal(report.resultShells, 2)
  assert(Math.abs(report.radialClearanceLowerMm - 1.2) < 1e-10)
  assert.equal(model.bodies[0].innerShells.length, 1)
  assert.equal(report.wallFaces.length, 12)
  const exchange = { format: 'step', maxCells: 1000000 }
  const file = run(op, { ...plan, step: { units: 'in', sharePoints: true } })
  assert.equal(file.model, null)
  assert.deepEqual(file.report, report)
  assert.deepEqual(file.metadataLoss, [])
  assert(file.step.includes('OSCAD_HISTORY/1'))
  const copy = run('brep_exchange_import', { ...exchange, text: file.step })
  // The STEP traversal orders wires by their owning face. Verify the complete
  // ledger and compare every reordered wire by ID, role and incident edges.
  const binding = (part: ReturnType<typeof JSON.parse>) => {
    const { loops, ...ids } = part.topologyIds
    const wire = (i: number) => ({
      id: loops[i],
      edges: part.loops[i].coedges.map(c => ids.edges[c.edge]).sort(),
    })
    return { ids, loops: [...loops].sort(), faces: part.faces.map(f => [wire(f.outer), ...f.holes.map(wire)]) }
  }
  assert.deepEqual(binding(copy.model), binding(model))
  const { massProperties: m } = run('brep_validate_continuous', {
    model: copy.model,
    massProperties: true,
    maxCells: 1000000,
    tolerance: 1e-6,
  })
  const v = Math.PI * (1080 - 288) - report.endCutMm3[0] - report.endCutMm3[1]
  assert(Math.abs(m.signedVolumeMm3 - v) < 1e-6)
  run(op, { ...plan, channel: { ...channel, radiiMm: [6.8, 10] } }, false)
  run(op, { ...plan, ends: [{ kind: 'counterbore', radiusMm: 7, depthMm: 2 }, { kind: 'sharp' }] })
  run(op, { ...plan, ends: [{ kind: 'sharp', radiusMm: 1 }, { kind: 'sharp' }] }, false)
  const occurrences = [0, 25.4].map(x => ({
    definition: 0,
    transform: [
      [1, 0, 0, x],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ],
  }))
  const grouped = run('brep_export_step_assembly', {
    definitions: [model],
    occurrences,
    units: 'in',
    maxCells: 1000000,
    groups: ['Pair'],
    parents: [0, 0],
    colours: [{ name: 'Ocean', rgb: [0, 0.2, 0.9] }, null],
  })
  assert(grouped.text.includes('Ocean'))
  assert(grouped.text.includes('Pair'))
  const read = run('brep_import_step_assembly', { text: grouped.text, maxCells: 1000000 })
  assert.equal(read.definitions.length, 1)
  assert.equal(read.occurrences.length, 2)
  assert(Math.abs(read.occurrences[1].transform[0][3] - 25.4) < 1e-10)
}

function checkChords(run: Query) {
  const primitive = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], height: 10, outerRadius: 12, innerRadius: 5 }
  const op = 'brep_edge_chords'
  const { model } = run('brep_make_primitive', { shape: primitive })
  const args = { model, edgeToleranceMm: 0.005, segments: 3, maxCells: 100000, parallelPairs: [[0, 1]] }
  const report = run(op, { ...args, includePoints: true })
  assert.deepEqual(report.edgeIds, model.topologyIds.edges)
  assert.equal(report.divisions[0], report.divisions[1])
  assert.equal(report.maximumErrorMm, Math.max(...report.edgeBoundsMm))
  assert(report.maximumErrorMm <= args.edgeToleranceMm)
  assert.equal(report.interiorCertified, false)
  for (let i = 0; i < report.edgeIds.length; i++) {
    const line = report.polylines[i]
    assert.equal(line.length, report.divisions[i] + 1)
    assert.equal(line.length, report.parameters[i].length)
    const [a, b] = model.edges[i].vertices
    assert.deepEqual(line[0], model.vertices[a].point)
    assert.deepEqual(line.at(-1), model.vertices[b].point)
  }
  run(op, { ...args, maxCells: 1 }, false)
  run(op, { ...args, edgeToleranceMm: 1e-14 }, false)
  run(op, { ...args, parallelPairs: [[0, model.edges.length]] }, false)
}
