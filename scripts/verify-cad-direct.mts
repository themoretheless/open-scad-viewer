import assert from 'node:assert/strict'
import { checkGenerators } from './verify-cad-contacts.mts'
import { readFileSync } from 'node:fs'

type Wire = ReturnType<typeof JSON.parse>
type Query = (op: string, args: object, success?: boolean) => Wire

/** Compare history including persistent identifiers and SHA-256 links on
 * both ABIs. The output of one call becomes the input of the next. */
export function checkDirect(run: Query) {
  checkFeatureHistory(run)
  checkProtocols(run)
  checkFreeSplines(run)
  checkOneSidedJets(run)
  checkGenerators(run)
  checkTensorGrids(run)
  checkBezierExtraction(run)
  const history = (action: string, state: Wire, args: object = {}, success = true) =>
    run('brep_direct_history', { action, document: state.document, current: state.model, ...args }, success)
  const commit = (s: Wire, change: object, success = true) => history('commit', s, { change }, success)
  const append = (s: Wire, id: string, edit: object) => commit(s, { type: 'append', id, edit })
  // The SHA roots are compared exactly as well as the control nets. A
  // platform-specific trigonometric result would invalidate even Undo.
  const gear = { kind: 'gear', teeth: 6, module: 1.5, height: 4, helixAngle: -12, herringbone: true }
  const wheel = run('brep_direct_history', { action: 'create', model: gear })
  const pole = { kind: 'tooth', gear, sector: 5, flank: 1, pole: 2, offsetMm: [0.001, -0.0005], preserveTangents: true }
  const changed = append(wheel, 'tooth', pole)
  const tooth = changed.steps[0].report
  assert.equal(tooth.nominalInvoluteCertified, false)
  assert.equal(tooth.tangentControlsPreserved, true)
  assert.deepEqual(wheel.model.topologyIds, changed.model.topologyIds)
  const index = changed.model.topologyIds.edges.indexOf(tooth.bottomEdgeId)
  assert.deepEqual(changed.model.edges[index].curve.controlPoints[pole.pole], [...tooth.controlAfterMm, 0])
  assert.equal(history('undo', changed).resultHash, wheel.resultHash)
  const side = append(changed, 'second', { ...pole, sector: 0, flank: 0 })
  assert.deepEqual(side.model.edges[index], changed.model.edges[index])
  assert.equal(history('redo', history('undo', side)).resultHash, side.resultHash)
  run('brep_direct_edit', { model: gear, edit: { ...pole, pole: 1 } }, false)
  run('brep_direct_edit', { model: gear, edit: { ...pole, gear: { ...gear, teeth: 8 } } }, false)
  for (const settings of [
    { teeth: 32, helixAngle: -35, bore: 44 },
    { teeth: 40, helixAngle: 35, internal: true, rimWidth: 0.4 },
  ]) {
    const model = { ...gear, height: 10, clearance: 0.1, backlash: 0.05, ...settings }
    const base = run('brep_direct_history', { action: 'create', model })
    const revision = append(base, 'tip', { ...pole, gear: model, sector: model.teeth - 1 })
    assert.deepEqual(revision.steps[0].report.winding, [1, -1])
    assert.notEqual(revision.resultHash, base.resultHash)
  }
  const torus = { kind: 'torus', center: [3, 4, -1], axis: [0, 0.6, 0.8], major: 7, minor: 2 }
  const start = run('brep_direct_history', { action: 'create', model: torus })
  const sized = append(start, 'wall', { kind: 'offset', face: 4, distanceMm: 0.5, scope: 'carrier' })
  assert.equal(sized.steps[0].edit.face, start.model.topologyIds.faces[4])
  assert(Math.abs(sized.steps[0].report.volumeAfterMm3 - 2 * Math.PI ** 2 * 7 * 2.5 ** 2) < 1e-7)
  const shifted = append(sized, 'shift', { kind: 'move', face: 7, scope: 'carrier', vectorMm: [2, -4, 1] })
  const reordered = commit(shifted, { type: 'reorder', id: 'shift', index: 0 })
  assert.equal(reordered.steps[0].id, 'shift')
  const disabled = commit(reordered, { type: 'suppress', id: 'wall', suppressed: true })
  assert.equal(disabled.steps[1].report, null)
  const undo = history('undo', disabled)
  assert.equal(undo.resultHash, reordered.resultHash)
  const redo = history('redo', undo)
  assert.deepEqual(redo, disabled)
  const resized = commit(undo, { type: 'revise', id: 'wall', edit: { ...undo.steps[1].edit, distanceMm: -0.25 } })
  assert.equal(resized.document.cursor, 4)
  history('redo', resized, {}, false)
  history('replay', resized, { current: start.model }, false)
  const bad = structuredClone(resized.document)
  bad.events[0].change.edit.distanceMm = 0.7
  history('replay', resized, { document: bad }, false)
  const first = history('checkout', resized, { cursor: 0 })
  assert.deepEqual(first.model, start.model)
  const tube = { kind: 'tube', origin: [1, 2, 3], axis: [0, 0, 1], outerRadius: 6, innerRadius: 5, height: 4 }
  const edited = run('brep_direct_edit', {
    model: tube,
    edit: { kind: 'replace', face: 4, target: { kind: 'tube', outerMm: 8, innerMm: 7.5 } },
  })
  assert.equal(edited.report.drivenFaceIds.length, 8)
  assert.equal(edited.report.adjacentFaceIds.length, 2)
  assert(Math.abs(edited.report.volumeAfterMm3 - Math.PI * 31) < 1e-7)
  const opts = { format: 'step', maxCells: 1000000 }
  const { text } = run('brep_exchange_export', { ...opts, model: edited.model, units: 'cm', sharePoints: true })
  const copy = run('brep_exchange_import', { ...opts, text })
  assert.deepEqual(copy.model.topologyIds.faces, edited.model.topologyIds.faces)
  const journal = run('brep_direct_history', { action: 'create', model: copy.model })
  const narrower = append(journal, 'bore', {
    kind: 'offset',
    scope: 'carrier',
    distanceMm: 0.25,
    face: edited.edit.face,
  })
  assert(Math.abs(narrower.steps[0].report.volumeAfterMm3 - 4 * Math.PI * (64 - 7.25 ** 2)) < 1e-7)
  history('replay', narrower)
  const block = run('brep_direct_history', {
    action: 'create',
    model: { kind: 'block', min: [0, 0, 0], max: [40, 30, 20] },
  })
  const grid = {
    kind: 'lighten',
    axis: 'z',
    pattern: 'grid',
    cellMm: 20,
    ribMm: 1.5,
    rimMm: 2,
    bottomMm: 2,
    topMm: 0,
    seed: 42,
    jitter: 0.5,
    lineWidthMm: 0.5,
    perimeters: 2,
  }
  const lightened = append(block, 'pattern', grid)
  assert.equal(lightened.model.faces.length, 26)
  const closed = commit(lightened, { type: 'revise', id: 'pattern', edit: { ...grid, topMm: 3 } })
  assert.equal(closed.model.bodies[0].innerShells.length, 4)
  assert.equal(history('undo', closed).resultHash, lightened.resultHash)
  const punched = commit(lightened, { type: 'revise', id: 'pattern', edit: { ...grid, bottomMm: 0 } })
  assert.equal(punched.steps[0].report.through, true)
  commit(lightened, { type: 'revise', id: 'pattern', edit: { ...grid, topMm: 18 } }, false)
  const profiled = append(block, 'sides', {
    kind: 'blend',
    edges: [
      { kind: 'round', edge: 8, radiiMm: [0.5, 1.25, 0.75] },
      { kind: 'g2', edge: 9, face: 5, firstMm: [1], otherMm: [1.5] },
      { kind: 'g3', edge: 10, face: 3, firstMm: [1.25, 2], otherMm: [1.5, 1.25] },
      { kind: 'chamfer', edge: 11, face: 4, firstMm: [2, 1], otherMm: [1.25] },
    ],
  })
  assert.equal(profiled.model.faces.length, 10)
  const matrix = [
    [0, 0, 1, 2],
    [1, 0, 0, 3],
    [0, 1, 0, 4],
    [0, 0, 0, 1],
  ]
  const placed = history('place', history('undo', profiled), { matrix })
  const onward = history('redo', placed)
  assert.deepEqual(onward, history('place', profiled, { matrix }))
  assert.deepEqual(history('undo', onward), placed)
  history('place', placed, { matrix: matrix.map(() => [0, 0, 0, 1]) }, false)
  history('place', placed, { matrix, current: block.model }, false)
  for (const i of [0, 1, 4, 5]) {
    const reference = block.model.topologyIds.edges[i]
    const horizontal = append(block, 'horizontal', { kind: 'fillet', edge: reference, radiusMm: 1 })
    assert.equal(horizontal.steps[0].report.capability, 'exact-simple-prism-convex-edge-fillet/1')
    const clean = append(horizontal, 'restore', {
      kind: 'defeature',
      fillets: true,
      pockets: false,
      holes: false,
      dryRun: false,
    })
    assert.equal(clean.model.faces.length, 6)
    assert.equal(history('undo', clean).resultHash, horizontal.resultHash)
    const bevel = append(block, 'bevel', { kind: 'chamfer', edge: i, distanceMm: 1 })
    assert.equal(bevel.steps[0].edit.edge, reference)
    assert.equal(bevel.model.faces.length, 7)
  }
  const wire = block.model.loops[block.model.faces[0].outer].coedges
  const midA = append(block, 'a', { kind: 'split-edge', edge: wire[0].edge, parameter: 0.375 })
  const midB = append(midA, 'b', { kind: 'split-edge', edge: wire[2].edge, parameter: 0.625 })
  const vertices = [block.model.vertices.length, midA.model.vertices.length]
  const cut = append(midB, 'cut', { kind: 'split-face', face: 0, vertices })
  assert.deepEqual(cut.steps[2].dependsOn, ['a', 'b'])
  assert.deepEqual(cut.steps[2].report.holeCounts, [0, 0])
  const joined = append(cut, 'join', { kind: 'join-faces', edge: cut.steps[2].report.edgeId })
  assert.equal(joined.model.faces.length, 6)
  const restored = append(joined, 'dissolve', {
    kind: 'join-edges',
    edge: block.model.edges.length,
    vertex: vertices[0],
  })
  assert.equal(restored.model.vertices.length, 9)
  assert.deepEqual(history('replay', restored), restored)
  const hidden = commit(restored, { type: 'suppress', id: 'a', suppressed: true })
  assert.deepEqual(
    hidden.steps.map((s: Wire) => !!s.report),
    [false, true, false, false, false],
  )
  run('brep_direct_edit', { model: block.model, edit: { kind: 'split-edge', edge: 0, parameter: 1 } }, false)
  run('brep_direct_edit', { model: block.model, edit: { kind: 'join-faces', edge: 0 } }, false)
  const edge = block.model.edges.findIndex(
    (e: Wire) => block.model.vertices[e.vertices[0]].point[2] !== block.model.vertices[e.vertices[1]].point[2],
  )
  const rounded = append(block, 'round', { kind: 'fillet', edge, radiusMm: 1 })
  const scan = run('brep_direct_edit', { model: rounded.model, edit: { kind: 'recognize' } })
  const feature = scan.report.features.find((f: Wire) => f.kind === 'fillet')
  assert(feature && feature.faceIds.length > 0)
  const edit = { kind: 'remove', feature: 'fillet', faceIds: feature.faceIds }
  const removed = append(rounded, 'simplify', edit)
  assert.deepEqual(removed.steps[1].dependsOn, ['round'])
  assert(Math.abs(removed.steps[1].report.volumeAfterMm3 - 24000) < 1e-7)
  commit(removed, { type: 'reorder', id: 'simplify', index: 0 }, false)
  run('brep_direct_edit', { model: removed.model, edit }, false)
  const skipped = commit(removed, { type: 'suppress', id: 'round', suppressed: true })
  assert.equal(skipped.steps[1].dangling, true)
  assert.equal(skipped.steps[1].report, null)
}

function checkFeatureHistory(run: Query) {
  const op = 'brep_feature_history'
  const stock = { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 }
  const plan = {
    boreRadiusMm: 6,
    cutHeightMm: 10,
    ends: [{ kind: 'sharp' }, { kind: 'chamfer', widthMm: 0.8, depthMm: 0.5 }],
  }
  const a = run(op, { action: 'create', kind: 'bore', stock, plan })
  const apply = (s: Wire, action: string, data: object = {}, ok = true) =>
    run(op, { action, document: s.document, current: s.model, ...data }, ok)
  const b = apply(a, 'revise', { plan: { ...plan, boreRadiusMm: 7 } })
  assert.equal(b.checkedRevisions, 2)
  const c = apply(b, 'undo')
  assert.deepEqual(c.model, a.model)
  const matrix = [
    [-1, 0, 0, 5],
    [0, 1, 0, 3],
    [0, 0, 1, 2],
    [0, 0, 0, 1],
  ]
  const moved = apply(c, 'place', { matrix })
  assert.deepEqual(moved.report, a.report)
  assert.equal(moved.reportFrame, 'local')
  assert.deepEqual(moved.document.placement, matrix)
  assert.equal(moved.checkedRevisions, 2)
  const redo = apply(moved, 'redo')
  assert.deepEqual(redo.report, b.report)
  assert.equal(redo.document.cursor, 1)
  assert.deepEqual(apply(redo, 'checkout', { cursor: 0 }).model, moved.model)
  assert.equal(apply(moved, 'verify').checkedRevisions, 2)
  apply(moved, 'replay', { current: a.model }, false)
  const invalid = structuredClone(moved.document)
  invalid.revisions[1].boreRadiusMm = 13
  apply(moved, 'verify', { document: invalid }, false)
  apply(moved, 'place', { document: invalid, matrix }, false)
}

function checkProtocols(run: Query) {
  const args = { format: 'step', maxCells: 1000000 }
  for (const [file, protocol] of [
    ['sphere-ap203', 'AP203'],
    ['torus-ap214', 'AP214'],
    ['cone-tip-ap242', 'AP242'],
    ['sector-ap242', 'AP242'],
    ['cylinder-arc-ap242', 'AP242'],
    ['inclined-bore-ap242', 'AP242'],
  ] as const) {
    const text = readFileSync(`crates/cad-step/tests/fixtures/${file}.step`, 'utf8')
    const { model, report } = run('brep_exchange_import', { ...args, text })
    assert.equal(report.protocol, protocol)
    assert.equal(report.metadataLoss.includes(protocol.toLowerCase() + '.geometry_only'), protocol !== 'AP242')
    if (file === 'inclined-bore-ap242') {
      run('brep_exchange_import', { ...args, text: text.replace('8.022837491738', '8.122837491738') }, false)
    }
    if (file !== 'sphere-ap203' && file !== 'inclined-bore-ap242') continue
    const output = run('brep_exchange_export', { ...args, model, units: 'mm', sharePoints: true })
    const back = run('brep_exchange_import', { ...args, text: output.text })
    assert.equal(back.report.identity.preserved, true)
    assert.deepEqual([...model.topologyIds.edges].sort(), [...back.model.topologyIds.edges].sort())
  }
}

function checkFreeSplines(run: Query) {
  const arc = {
    degree: 2,
    knots: [-3, -3, -3, 5, 5, 5],
    controlPoints: [
      [3, 0, 7],
      [3, 3, 7],
      [0, 3, 7],
    ],
    weights: [1, Math.SQRT1_2, 1],
    periodic: false,
  }
  const sheet = {
    degreeU: 2,
    degreeV: 1,
    knotsU: arc.knots,
    knotsV: [2, 2, 8, 8],
    controlPoints: arc.controlPoints.map(p => [p, [p[0], p[1], 11]]),
    weights: arc.weights.map(w => [w, w]),
    periodicU: false,
    periodicV: false,
  }
  const explicit = { geometry: { kind: 'curves', curves: [arc] }, units: 'mm', toleranceMm: 1e-7 }
  const signed = {
    ...arc,
    controlPoints: [
      [-2, 4, -8],
      [2, 4, -8],
      [2, -4, 8],
    ],
  }
  const inGeometry = { kind: 'curves', curves: [signed] }
  const inch = run('nurbs_export_step_splines', { ...explicit, geometry: inGeometry, units: 'in' })
  assert.deepEqual(run('nurbs_import_step_splines', { text: inch.text }).geometry, inGeometry)
  const { periodic, ...implicitArc } = arc
  assert.equal(periodic, false)
  assert.deepEqual(
    run('nurbs_export_step_splines', { ...explicit, geometry: { kind: 'curves', curves: [implicitArc] } }),
    run('nurbs_export_step_splines', explicit),
  )
  run(
    'nurbs_export_step_splines',
    { ...explicit, geometry: { kind: 'curves', curves: [{ ...arc, holes: [] }] } },
    false,
  )
  for (const geometry of [
    { kind: 'curves', curves: [arc] },
    { kind: 'surfaces', surfaces: [sheet] },
  ]) {
    const options = { geometry, units: 'mm', toleranceMm: 1e-7 }
    const file = run('nurbs_export_step_splines', options)
    assert.equal(file.report.solid, false)
    const read = (text: string, ok = true) => run('nurbs_import_step_splines', { text }, ok)
    const result = read(file.text)
    assert.deepEqual(result.geometry, geometry)
    assert.deepEqual(result.report, file.report)
    read(file.text.replace('END-ISO-10303-21;', ''), false)
    read(file.text.replace('DATA;', "DATA; #900=MANIFOLD_SOLID_BREP('',#1);"), false)
    const sparse = file.text.replace(/#1\b/g, '#4294967295')
    assert.deepEqual(read(sparse), result)
    read(sparse.replaceAll('#4294967295', '#4294967296'), false)
    if (geometry.kind === 'surfaces') {
      const trim = file.text.replace(/(RECTANGULAR_TRIMMED_SURFACE\('',#\d+,)[^;]+/, '$1 4.,-2.,3.,5.,.F.,.T.)')
      assert.deepEqual(read(trim).basisWindows, [[4, -2, 3, 5]])
      read(trim.replace('.F.,.T.)', '.T.,.T.)'), false)
    } else {
      read(file.text.replace('B_SPLINE_CURVE(2,', 'B_SPLINE_CURVE(4294967298,'), false)
    }
    run('nurbs_export_step_splines', { ...options, geometry: { ...geometry, trim: [] } }, false)
  }
}

function checkOneSidedJets(run: Query) {
  const curve = {
    degree: 1,
    knots: [-2, -2, 0, 1, 1],
    controlPoints: [
      [0, 0],
      [2, 0],
      [2, 4],
    ],
    weights: [1, 2, 1],
  }
  const apply = (query: object, ok = true) => run('nurbs_derivatives', { query }, ok)?.result?.values
  const sides = ['left', 'right']
  const line = { kind: 'curve', curve, order: 16, samples: sides.map(side => ({ u: 0, side })) }
  const [a, b] = apply(line)
  assert.deepEqual(a[1], [0.5, 0])
  assert.deepEqual(b[1], [0, 2])
  apply({ ...line, order: 17 }, false)
  apply({ ...line, samples: [{ u: 1, side: 'right' }] }, false)
  const grid = [-1, 0, 1]
  const surface = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-1, -1, 0, 1, 1],
    knotsV: [-1, -1, 0, 1, 1],
    controlPoints: grid.map(u => grid.map(v => [u, v, Math.abs(u) + 2 * Math.abs(v) + u * v])),
    weights: grid.map(() => [1, 1, 1]),
  }
  const samples = sides.flatMap(sideU => sides.map(sideV => ({ u: 0, v: 0, sideU, sideV })))
  const normals = apply({ kind: 'normals', surface, samples })
  const derivatives = apply({ kind: 'surface', surface, order: 2, samples })
  for (const [i, s] of samples.entries()) {
    assert.deepEqual(derivatives[i][1][1], [0, 0, 1])
    assert(Math.abs(normals[i][0] - (s.sideU === 'left' ? 1 : -1) / Math.sqrt(6)) < 1e-14)
    assert(Math.abs(normals[i][1] - (s.sideV === 'left' ? 2 : -2) / Math.sqrt(6)) < 1e-14)
  }
  apply({ kind: 'normals', surface, samples: [{ u: 0, v: 0, sideV: 'both' }] }, false)
  apply({ kind: 'surface', surface, order: 16, samples: Array(54).fill(samples[0]) }, false)
}

function checkTensorGrids(run: Query) {
  const shape = { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], radius: 2, heights: [0, 8] }
  const root = run('brep_direct_history', { action: 'create', model: shape })
  const faces = [0, 1, 2, 3]
  const grid = { model: root.model, mode: 'grid', faces }
  const one = run('brep_merge_faces', grid)
  assert.deepEqual(one.proof.grids, [{ dimensions: [4, 1], closed: [true, false], faces }])
  assert.equal(one.proof.checkedSeams, 4)
  assert.equal(one.removedEdges.length, 3)
  run('brep_merge_faces', { ...grid, maxWork: 3 }, false)
  run('brep_merge_faces', { ...grid, faces: [0, 2] }, false)
  const change = { type: 'append', id: 'grid', edit: { kind: 'merge-grid', faceIds: faces } }
  const step = run('brep_direct_history', { action: 'commit', document: root.document, current: root.model, change })
  assert.deepEqual(step.model, one.model)
  assert.deepEqual(step.steps[0].report.mergedFaceIds, [one.merges[0].child])
  const undo = run('brep_direct_history', { action: 'undo', document: step.document, current: step.model })
  assert.equal(undo.resultHash, root.resultHash)
  assert.equal(
    run('brep_direct_history', { action: 'redo', document: undo.document, current: undo.model }).resultHash,
    step.resultHash,
  )
  for (const [stock, n] of [
    [{ kind: 'sphere', center: [0, 0, 0], radius: 2, poleCharts: true }, 8],
    [{ kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 3, minor: 1 }, 16],
  ] as const) {
    const { model } = run('brep_make_primitive', { shape: stock })
    const all = run('brep_merge_faces', { model, mode: 'grid', faces: Array.from({ length: n }, (_, i) => i) })
    assert.equal(all.model.faces.length, 1)
    const exchange = { format: 'step', maxCells: 1_000_000 }
    const { text } = run('brep_exchange_export', { ...exchange, model: all.model, units: 'mm', sharePoints: true })
    const back = run('brep_exchange_import', { ...exchange, text })
    assert.equal(back.report.identity.preserved, true)
    assert.deepEqual(back.model.topologyIds.faces, all.model.topologyIds.faces)
  }
}

function checkBezierExtraction(run: Query) {
  const curve = {
    degree: 2,
    knots: [-2, -1, 0, 1, 2, 3, 4, 5, 6],
    weights: [1, 2, 3, 4, 1, 2],
    periodic: true,
    controlPoints: [
      [0, 0, 0],
      [2, 0, 0],
      [2, 2, 0],
      [0, 2, 0],
      [0, 0, 0],
      [2, 0, 0],
    ],
  }
  const query = { kind: 'curve', curve }
  const call = (args: object = {}, ok = true) => run('nurbs_extract_bezier', { query, ...args }, ok)
  const seg = call({ maxElements: 1, offset: 1 })
  assert.deepEqual(seg.shape, [4, 1])
  assert.equal(seg.next, 2)
  assert.deepEqual(seg.u, [
    {
      first: 1,
      index: 1,
      span: [1, 2],
      matrix: [
        [0.5, 0.5, 0],
        [0, 1, 0],
        [0, 0.5, 0.5],
      ],
    },
  ])
  assert.deepEqual(seg.geometry.curves[0].weights, [2.5, 3, 3.5])
  call({ offset: 4 }, false)
  call({ maxElements: 0 }, false)
  call({ query: { ...query, curve: { ...curve, unbounded: true } } }, false)
  const surface = {
    degreeU: 2,
    degreeV: 1,
    knotsU: curve.knots,
    knotsV: [-1, -1, 0, 1, 1],
    periodicU: true,
    weights: curve.weights.map(w => [w, w, w]),
    controlPoints: curve.controlPoints.map(([x, y]) => [0, 2, 3].map(z => [x, y, z])),
  }
  const patches = call({ query: { kind: 'surface', surface }, offset: 3, maxElements: 4 })
  assert.deepEqual(patches.shape, [4, 2])
  assert.equal(patches.next, 7)
  assert.equal(patches.geometry.surfaces.length, 4)
  assert.deepEqual(patches.geometry.surfaces[0].knotsV, [0, 0, 1, 1])
  assert.deepEqual(patches.geometry.surfaces[3].knotsU, [3, 3, 3, 4, 4, 4])
  const { text } = run('nurbs_export_step_splines', { geometry: patches.geometry, toleranceMm: 1e-7, units: 'mm' })
  assert.deepEqual(run('nurbs_import_step_splines', { text }).geometry, patches.geometry)
}
