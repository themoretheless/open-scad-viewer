import assert from 'node:assert/strict'
type Wire = ReturnType<typeof JSON.parse>
type Query = (op: string, args: object, success?: boolean) => Wire

export function checkGenerators(run: Query) {
  checkAtlas(run)
  checkPatchCharts(run)
  checkRepeatedContact(run)
  checkRegular(run)
  const shape = { kind: 'frustum', origin: [0, 0, 0], axis: [0, 0, 1], height: 5, bottomRadius: 3, topRadius: 1 }
  const frustum = run('brep_make_primitive', { shape }).model
  const cone = run('brep_make_primitive', { shape: { ...shape, topRadius: 0 } }).model
  const cylinder = run('brep_make_primitive', {
    shape: { kind: 'cylinder', origin: shape.origin, axis: shape.axis, radius: 2, heights: [0, 8] },
  }).model
  const patch = (corners: number[][][]) =>
    run('brep_make_uv_sheet', {
      surface: {
        degreeU: 1,
        degreeV: 1,
        knotsU: [0, 0, 1, 1],
        knotsV: [0, 0, 1, 1],
        weights: [
          [1, 1],
          [1, 1],
        ],
        controlPoints: corners,
        periodicU: false,
        periodicV: false,
      },
      reversed: false,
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
  const through = (a: number, b: number) =>
    patch([
      [
        [a, -4, -5],
        [b, -4, 10],
      ],
      [
        [a, 4, -5],
        [b, 4, 10],
      ],
    ])
  const contact = run('brep_intersect_plane_cone', { first: through(5, -1), second: frustum })
  assert.equal(contact.components.length, 1)
  const line = contact.components[0]
  assert.equal(line.multiplicity, 2)
  assert.deepEqual(line.start, [3, 0, 0])
  assert.deepEqual(line.end, [1, 0, 5])
  assert.equal(line.coneUv.length, 2)
  assert.equal(run('brep_intersect_plane_cone', { first: through(2.5, -0.5), second: frustum }).components.length, 2)
  const apex = patch([
    [
      [-4, -4, 5],
      [-4, 4, 5],
    ],
    [
      [4, -4, 5],
      [4, 4, 5],
    ],
  ])
  const singular = run('brep_intersect_plane_cone', { first: apex, second: cone })
  assert.deepEqual(singular.components[0].point, [0, 0, 5])
  assert.equal(singular.components[0].coneUv.length, 4)
  const test = (x: number) => run('brep_intersect_plane_cylinder', { first: through(x, x), second: cylinder })
  assert.equal(test(2).components[0].multiplicity, 2)
  assert.equal(test(2 + Number.EPSILON * 2).coverage, 'incomplete')
  const first = patch([
    [
      [-5, -6, 1],
      [-5, 6, 7],
    ],
    [
      [5, -6, 1],
      [5, 6, 7],
    ],
  ])
  const tilted = (maxBoxes: number) =>
    run('brep_intersect_plane_cylinder', { first, second: cylinder, options: { maxBoxes } })
  const full = tilted(8192)
  const { cylinderUv, curve } = full.components[0]
  assert.equal(full.components[0].kind, 'ellipse')
  assert.equal(full.components[0].full, true)
  assert.equal(new Set(cylinderUv.map((p: { patch: number }) => p.patch)).size, 4)
  let clock = curve.knots[0]
  for (const { arcs } of cylinderUv)
    for (const arc of arcs) {
      assert.equal(arc.degree, 4)
      assert.equal(arc.knots[0], clock)
      clock = arc.knots.at(-1)
    }
  assert.equal(clock, curve.knots.at(-1))
  assert(full.boxesVisited >= 5)
  const limited = tilted(3)
  assert.equal(limited.components[0].cylinderUv, null)
  assert.equal(limited.boxesVisited, 3)
  assert.deepEqual(limited.components[0].curve, curve)
  const lower = patch([
    [
      [-5, -6, 1],
      [-5, 6, 4],
    ],
    [
      [5, -6, 1],
      [5, 6, 4],
    ],
  ])
  const round = run('brep_intersect_plane_cone', { first: lower, second: frustum }).components[0]
  assert.equal(round.kind, 'ellipse')
  assert.equal(new Set(round.coneUv.map((p: { patch: number }) => p.patch)).size, 4)

  const flat = (z: number, x = -5) =>
    patch([
      [
        [x, -5, z],
        [x, 5, z],
      ],
      [
        [5, -5, z],
        [5, 5, z],
      ],
    ])
  for (const poleCharts of [true, false]) {
    const sphere = run('brep_make_primitive', {
      shape: { kind: 'sphere', center: shape.origin, radius: 2, poleCharts },
    }).model
    const at = (z: number) => run('brep_intersect_plane_sphere', { first: flat(z), second: sphere })
    const pole = at(2)
    assert.equal(pole.components.length, 1)
    const p = pole.components[0]
    assert.deepEqual(p.point, [0, 0, 2])
    assert.equal(p.multiplicity, 2)
    assert.equal(p.sphereUv.length, 4)
    for (const uv of p.sphereUv) assert.equal(uv.endUv !== null, poleCharts)
    assert.equal(at(2 - Number.EPSILON).coverage, 'incomplete')
  }
  const solid = run('brep_make_primitive', { shape: { kind: 'sphere', center: shape.origin, radius: 33 } }).model
  const tiltedPlane = patch([
    [
      [19, 31, 9],
      [5, 17, 33],
    ],
    [
      [31, 19, 9],
      [17, 5, 33],
    ],
  ])
  const support = run('brep_intersect_plane_sphere', { first: tiltedPlane, second: solid })
  assert.deepEqual(support.components[0].point, [18, 18, 21])
  assert.deepEqual(support.components[0].sphereUv[0].uv, [1 / 3, 1 / 3])
  const torus = run('brep_make_primitive', {
    shape: { kind: 'torus', center: shape.origin, axis: shape.axis, major: 3, minor: 1 },
  }).model
  const slice = (first: object, maxBoxes = 8192) =>
    run('brep_intersect_plane_torus', { first, second: torus, options: { maxBoxes } })
  const parallel = slice(flat(1))
  assert.equal(parallel.components.length, 1)
  assert.equal(parallel.components[0].multiplicity, 2)
  assert.equal(parallel.components[0].torusUv.length, 8)
  assert.equal(slice(flat(-1, 0.5)).components[0].full, false)
  const short = slice(flat(1), 3)
  assert.equal(short.unresolved[0].reason, 'budget_exceeded')
  assert.equal(short.components.length, 0)
  const point = slice(through(4, 4))
  assert.equal(point.components.length, 1)
  assert.deepEqual(point.components[0].point, [4, 0, 0])
  assert.equal(point.components[0].torusUv.length, 4)

  const ball = (x: number, radius: number, poleCharts = false) => ({
    kind: 'sphere',
    center: [x, 0, 0],
    radius,
    poleCharts,
  })
  const a = ball(0, 3)
  const b = ball(5, 2, true)
  const c = ball(2, 1)
  const pair = (first: object, second: object) =>
    run('brep_intersect_sphere_sphere', {
      first: run('brep_make_primitive', { shape: first }).model,
      second: run('brep_make_primitive', { shape: second }).model,
    })
  const external = pair(a, b).components[0]
  assert.equal(external.relation, 'external')
  assert.equal(external.multiplicity, 2)
  assert.deepEqual(external.point, [3, 0, 0])
  assert.equal(pair(a, c).components[0].relation, 'second_inside_first')
  assert.equal(pair(c, a).components[0].relation, 'first_inside_second')
  assert.equal(pair(a, ball(5 + 1e-14, 2)).coverage, 'incomplete')
  const combine = (first: object, second: object, operation: string, ok = true) =>
    run('brep_solid_boolean', { first, second, operation }, ok)?.model
  assert.equal(combine(a, b, 'intersection').bodies.length, 0)
  assert.equal(combine(c, a, 'difference').bodies.length, 0)
  assert.deepEqual(combine(a, c, 'intersection'), run('brep_make_primitive', { shape: c }).model)
  assert.deepEqual(combine(c, a, 'union'), run('brep_make_primitive', { shape: a }).model)
  combine(a, b, 'union', false)
  combine(a, c, 'difference', false)

  const sphereAt = (x: number, z: number, radius: number, poleCharts = false) =>
    run('brep_make_primitive', {
      shape: { ...ball(x, radius, poleCharts), center: [x, 0, z] },
    }).model
  const taper = run('brep_make_primitive', { shape: { ...shape, bottomRadius: 2, topRadius: 8, height: 8 } }).model
  const contacts = [
    {
      body: cylinder,
      kind: 'cylinder',
      inner: sphereAt(1, 4, 1),
      outer: sphereAt(3, 4, 1, true),
      site: 'side',
      point: [2, 0, 4],
    },
    {
      body: cylinder,
      kind: 'cylinder',
      inner: sphereAt(0.5, 1, 1, true),
      outer: sphereAt(0.5, -1, 1),
      site: 'cap',
      point: [0.5, 0, 0],
    },
    {
      body: taper,
      kind: 'cone',
      inner: sphereAt(4, 4.75, 1.25),
      outer: sphereAt(9, 1, 5),
      site: 'side',
      point: [5, 0, 4],
    },
  ]
  for (const { body, kind, inner, outer, site, point } of contacts) {
    const hit = (first: object, maxBoxes = 8192) =>
      run('brep_intersect_sphere_' + kind, { first, second: body, options: { maxBoxes } })
    const result = hit(inner)
    const component = result.components[0]
    assert.equal(result.components.length, 1)
    assert.deepEqual(component.point, point)
    assert.equal(component.site, site)
    assert.equal(component.relation, 'first_inside_second')
    assert.equal(component[kind + 'Uv'].length, site === 'cap' ? 1 : 2)
    assert.equal(component.multiplicity, 2)
    assert.equal(hit(outer).components[0].relation, 'external')
    const short = hit(inner, result.boxesVisited - 1)
    assert.equal(short.components.length, 0)
    assert.equal(short.unresolved[0].reason, 'budget_exceeded')
    assert.deepEqual(combine(inner, body, 'union'), body)
    assert.deepEqual(combine(body, inner, 'intersection'), inner)
    assert.equal(combine(inner, body, 'difference').faces.length, 0)
    assert.equal(combine(body, outer, 'intersection').faces.length, 0)
    assert.deepEqual(combine(body, outer, 'difference'), body)
    combine(body, inner, 'difference', false)
    combine(outer, body, 'union', false)
  }
}

function checkAtlas(run: Query) {
  const surface = {
    degreeU: 2,
    degreeV: 2,
    knotsU: [0, 0, 0, 1, 1, 1],
    knotsV: [0, 0, 0, 0.5, 0.5, 1, 1, 1],
    controlPoints: [1, -3, 9].map((x, i) => [2, 1, 0, 1, 3].map((y, j) => [i / 2, j / 4, x + y])),
    weights: Array.from({ length: 3 }, () => Array(5).fill(1)),
  }
  const second = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-2, -2, 6, 6],
    knotsV: [1, 1, 3, 3],
    controlPoints: [1, 0].map(y => [0, 1].map(x => [x, y, 0])),
    weights: [
      [2, 2],
      [2, 2],
    ],
  }
  const hit = run('nurbs_quadratic_contacts', { surface, second })
  assert.equal(hit.status, 'resolved')
  assert.equal(hit.points.length, 1)
  assert.deepEqual(hit.points[0].first, [0.25, 0.5])
  assert.deepEqual(hit.points[0].second, [2, 1.5])
  assert.equal(hit.points[0].multiplicity, 1)
  assert.equal(
    run('nurbs_quadratic_contacts', { surface, second, options: { maxBoxes: hit.boxesVisited - 1 } }).status,
    'unresolved',
  )
}

function checkPatchCharts(run: Query) {
  const flat = {
    degreeU: 1,
    degreeV: 1,
    knotsU: [-1, -1, 5, 5],
    knotsV: [2, 2, 3, 3],
    controlPoints: [0, 1].map(x => [0, 1].map(y => [x, y, 0])),
    weights: [
      [1, 1],
      [1, 1],
    ],
  }
  const side = { ...flat, controlPoints: [0, 1].map(z => [0, 1].map(y => [1, y, z])) }
  const patches = { patches: [flat, side], faceIds: [41, 41] }
  const op = 'nurbs_patches_tessellate'
  const r = run(op, { patches, segments: [1, 2], charts: true })
  assert.equal(r.charts.length, 2)
  assert.equal(r.positions.length, 27)
  assert.deepEqual(r.faceIds, Array(8).fill(41))
  assert.deepEqual(r.charts[0].segments, [1, 2])
  let corner = 0
  for (const [patch, chart] of r.charts.entries()) {
    for (const local of chart.indices) {
      const index = r.indices[corner++] * 3
      const u = (chart.uv[2 * local] + 1) / 6,
        v = chart.uv[2 * local + 1] - 2
      assert.deepEqual(r.positions.slice(index, index + 3), patch ? [1, v, u] : [u, v, 0])
    }
  }
  assert.equal(corner, r.indices.length)
  assert.equal(run(op, { patches, segments: 2 }).charts, undefined)
  for (const segments of [[1, 0], [128, 128], 17, 'adaptive']) run(op, { patches, segments }, false)
  const crease = {
    ...flat,
    knotsU: [0, 0, 0.213, 1, 1],
    controlPoints: [
      ...flat.controlPoints.slice(0, 1),
      [
        [0.5, 0, 2],
        [0.5, 1, 2],
      ],
      flat.controlPoints[1],
    ],
    weights: Array(3).fill([1, 1]),
  }
  run(op, { patches: { patches: [crease], faceIds: [99] }, segments: [100, 100] }, false)
}

function checkRepeatedContact(run: Query) {
  const n = 6,
    factorial = [1, 1, 2, 6, 24, 120, 720]
  const knots = [...Array(n + 1).fill(0), ...Array(n + 1).fill(1)]
  const surface = {
    degreeU: n,
    degreeV: n,
    knotsU: knots,
    knotsV: knots,
    controlPoints: factorial.map((a, i) => factorial.map((b, j) => [i, j, i + j === n ? a * b * (j % 2 ? -1 : 1) : 0])),
    weights: factorial.map(() => Array(n + 1).fill(1)),
  }
  const section = run('nurbs_quadratic_contacts', { surface, plane: { normal: [0, 0, 1], offset: 0 } })
  assert.equal(section.status, 'resolved')
  assert.equal(section.branches.length, 1)
  assert.equal(section.branches[0].multiplicity, n)
  const path = section.branches[0].first.controlPoints
  assert.deepEqual(path[0], [0, 0])
  assert.deepEqual(path.at(-1), [1, 1])
  assert(path.every(([x, y]: number[]) => x === y))
}

function checkRegular(run: Query) {
  const row = [0, 1, 2, 3]
  const k = [0, 0, 0, 0, 1, 1, 1, 1]
  const first = {
    degreeU: 3,
    degreeV: 3,
    knotsU: k,
    knotsV: k,
    weights: row.map(() => row.map(() => 1)),
    controlPoints: row.map(i => row.map(j => [i, j, j + Number(j === 3) - 0.25 - Number(i === 3)])),
  }
  const second = {
    ...first,
    knotsU: [-2, -2, -2, -2, 5, 5, 5, 5],
    knotsV: [11, 11, 11, 11, 15, 15, 15, 15],
    controlPoints: row.map(i => row.map(j => [i, j, 0])),
  }
  const args = { surface: first, second }
  const a = run('nurbs_quadratic_contacts', args)
  assert.equal(a.status, 'resolved')
  assert.equal(a.branches.length, 1)
  const b = a.branches[0]
  assert.equal(b.axis, 'v')
  assert.equal(b.multiplicity, 1)
  assert(b.uvErrorUpper <= 1e-10 && b.imageErrorUpper <= 1e-9)
  assert.equal(
    run('nurbs_quadratic_contacts', { ...args, options: { maxBoxes: a.boxesVisited - 1 } }).status,
    'unresolved',
  )
  const section = run('brep_intersect_surface_surface', { first, second })
  assert.equal(section.coverage, 'numerically_resolved')
  const [curve] = section.components
  for (const fraction of [0, 0.5, 1]) {
    const on = (trace: Wire) => run('brep_intersection_trace_evaluate', { trace, fraction })
    const p = on(curve.first),
      q = on(curve.second)
    assert(Math.hypot(...p.point.map((x: number, i: number) => x - q.point[i])) < 1e-9)
  }
  const c = [4, -1, 0, -1, 4]
  const knots = [0, 0, 0, 0, 0, 1, 1, 1, 1, 1]
  const surface = {
    degreeU: 4,
    degreeV: 4,
    knotsU: knots,
    knotsV: knots,
    weights: c.map(() => c.map(() => 1)),
    controlPoints: c.map((x, i) => c.map((y, j) => [i, j, x + y - 1.25])),
  }
  const loop = run('nurbs_quadratic_contacts', { surface, plane: { normal: [0, 0, 1], offset: 0 } })
  assert.equal(loop.axis, 'mixed')
  for (const axis of ['u', 'v']) assert(loop.branches.some((b: Wire) => b.axis === axis))
}
