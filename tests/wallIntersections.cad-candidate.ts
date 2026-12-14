import { beforeAll, expect, it } from 'vitest'
import { callGeometryRust, warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { evaluateNurbsCurve, type NurbsCurve } from '../src/kernel/nurbsCurve'
import { evaluateNurbsSurface } from '../src/kernel/nurbsSurface'
import { createBrepCylinder, createBrepFrustum, type NurbsBrep } from '../src/kernel/geometry/brep'
import {
  intersectPlaneCylinder,
  intersectPlaneCone,
  intersectPlaneSphere,
  intersectPlaneTorus,
  intersectSphereSphere,
  intersectSphereCone,
  intersectSphereCylinder,
} from '../src/kernel/geometry/intersections'
import type { CylinderPatchCurveLift } from '../src/kernel/geometry/analyticIntersections'

beforeAll(async () => {
  await warmGeometryKernel()
})

function sheet(controlPoints: number[][][]) {
  return callGeometryRust<{ model: NurbsBrep }>('brep_make_uv_sheet', {
    surface: {
      controlPoints,
      degreeU: 1,
      degreeV: 1,
      knotsU: [0, 0, 1, 1],
      knotsV: [0, 0, 1, 1],
      weights: [
        [1, 1],
        [1, 1],
      ],
      periodicU: false,
      periodicV: false,
    },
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
    toleranceMm: 1e-7,
    reversed: false,
  }).model
}

function verifyClock(model: NurbsBrep, world: NurbsCurve, lifts: CylinderPatchCurveLift[] | null, degree: number) {
  let previous = world.knots[0]
  expect(lifts?.length).toBeGreaterThan(0)
  for (const { patch, arcs } of lifts!)
    for (const arc of arcs) {
      expect(arc.degree).toBe(degree)
      const start = arc.knots[0],
        end = arc.knots.at(-1)!
      expect(start).toBe(previous)
      expect(end).toBeGreaterThan(start)
      for (let i = 0; i <= 10; i++) {
        const t = i === 10 ? end : start + ((end - start) * i) / 10
        const p = evaluateNurbsCurve(world, t).point
        const [u, v] = evaluateNurbsCurve(arc, t).point
        const bound = (x: number) => Math.max(0, Math.min(1, x))
        const q = evaluateNurbsSurface(model.faces[patch].surface, bound(u), bound(v)).point
        expect(Math.hypot(...p.map((x, k) => x - q[k]))).toBeLessThan(1e-9)
      }
      previous = end
    }
  expect(previous).toBe(world.knots.at(-1))
}

it('maps a narrowing generator to both incident side charts without reversing its radius', () => {
  const cone = createBrepFrustum(3, 1, 5)
  const cut = sheet([
    [
      [5, -4, -5],
      [-1, -4, 10],
    ],
    [
      [5, 4, -5],
      [-1, 4, 10],
    ],
  ])
  const r = intersectPlaneCone(cut, cone)
  expect(r.unresolved).toEqual([])
  expect(r.components).toHaveLength(1)
  const hit = r.components[0]
  if (hit.kind !== 'line') throw Error('missing generator')
  expect(hit).toMatchObject({ start: [3, 0, 0], end: [1, 0, 5], contact: 'tangent', multiplicity: 2 })
  expect(hit.coneUv).toHaveLength(2)
  for (const lift of hit.coneUv) verifyClock(cone, hit.curve, [lift], 1)
})

it('keeps full and clipped conic clocks and discards all side spans after exhausting the budget', () => {
  const cut = sheet([
    [
      [-5, -6, 1],
      [-5, 6, 7],
    ],
    [
      [5, -6, 1],
      [5, 6, 7],
    ],
  ])
  const cylinder = createBrepCylinder(2, 8)
  const r = intersectPlaneCylinder(cut, cylinder)
  const full = r.components[0]
  if (full.kind !== 'ellipse') throw Error('missing full ellipse')
  expect(full.full).toBe(true)
  verifyClock(cylinder, full.curve, full.cylinderUv, 4)
  const reduced = intersectPlaneCylinder(cut, cylinder, { maxBoxes: 3 })
  expect(reduced).toMatchObject({ boxesVisited: 3, components: [{ curve: full.curve, cylinderUv: null }] })
  const low = sheet([
    [
      [-5, -6, -2],
      [-5, 6, 4],
    ],
    [
      [5, -6, -2],
      [5, 6, 4],
    ],
  ])
  const frustum = createBrepFrustum(3, 1, 5)
  const trimmed = intersectPlaneCone(low, frustum).components[0]
  if (trimmed.kind !== 'ellipse') throw Error('missing clipped ellipse')
  expect(trimmed.full).toBe(false)
  verifyClock(frustum, trimmed.curve, trimmed.coneUv, 4)
})

function primitive(shape: object) {
  return callGeometryRust<{ model: NurbsBrep }>('brep_make_primitive', { shape }).model
}
function ball(center: number[], radius: number, poleCharts = false) {
  return primitive({ kind: 'sphere', center, radius, poleCharts })
}
function flat(z: number, x = -5) {
  return sheet([
    [
      [x, -5, z],
      [x, 5, z],
    ],
    [
      [5, -5, z],
      [5, 5, z],
    ],
  ])
}

it('resolves the nonbinary supporting parameter and every preimage of an exact pole', () => {
  for (const poleCharts of [true, false]) {
    const model = ball([0, 0, 0], 2, poleCharts)
    const hit = intersectPlaneSphere(flat(2), model).components[0]
    if (hit.kind !== 'point') throw Error('missing pole')
    expect(hit.point).toEqual([0, 0, 2])
    expect(hit.sphereUv).toHaveLength(4)
    for (const { patch, uv, endUv } of hit.sphereUv) {
      expect(endUv !== null).toBe(poleCharts)
      for (const t of [0, 0.125, 0.5, 0.875, 1]) {
        const [u, v] = uv.map((value, k) => value + t * ((endUv ?? uv)[k] - value))
        expect(evaluateNurbsSurface(model.faces[patch].surface, u, v).point).toEqual(hit.point)
      }
    }
    expect(intersectPlaneSphere(flat(2 - Number.EPSILON), model).coverage).toBe('incomplete')
  }
  const tilted = sheet([
    [
      [19, 31, 9],
      [5, 17, 33],
    ],
    [
      [31, 19, 9],
      [17, 5, 33],
    ],
  ])
  const support = intersectPlaneSphere(tilted, ball([0, 0, 0], 33)).components[0]
  expect(support).toMatchObject({ point: [18, 18, 21], sphereUv: [{ uv: [1 / 3, 1 / 3] }], multiplicity: 2 })
})

it('checks both seam lifts of every torus parallel, including a clipped double arc', () => {
  const torus = primitive({ kind: 'torus', center: [0, 0, 0], axis: [0, 0, 1], major: 3, minor: 1 })
  for (const [z, x] of [
    [1, -5],
    [-1, 0.5],
  ]) {
    const cut = flat(z, x)
    const r = intersectPlaneTorus(cut, torus)
    expect(r.unresolved).toEqual([])
    expect(r.components.length).toBeGreaterThan(0)
    for (const component of r.components) {
      if (component.kind !== 'circle') throw Error('missing double parallel')
      expect(component).toMatchObject({ full: x === -5, contact: 'tangent', multiplicity: 2 })
      for (const k of [0, 1])
        verifyClock(
          torus,
          component.curve,
          component.torusUv.filter((_, i) => i % 2 === k),
          4,
        )
    }
    const capped = intersectPlaneTorus(cut, torus, { maxBoxes: 3 })
    expect(capped.components).toEqual([])
    expect(capped.unresolved[0].reason).toBe('budget_exceeded')
  }
})

function combine(first: NurbsBrep, second: NurbsBrep, operation: string) {
  return callGeometryRust<{ model: NurbsBrep }>('brep_solid_boolean', { first, second, operation }).model
}

it('preserves the two support preimages when the sphere operands are exchanged', () => {
  const a = ball([0, 0, 0], 3),
    b = ball([2, 0, 0], 1, true)
  const direct = intersectSphereSphere(a, b).components[0]
  const reverse = intersectSphereSphere(b, a).components[0]
  if (direct.kind !== 'point' || reverse.kind !== 'point') throw Error('missing isolated support')
  expect(direct).toMatchObject({ point: [3, 0, 0], relation: 'second_inside_first' })
  expect(reverse).toMatchObject({
    point: direct.point,
    firstUv: direct.secondUv,
    secondUv: direct.firstUv,
    relation: 'first_inside_second',
  })
  expect(combine(a, b, 'intersection')).toEqual(b)
  expect(() => combine(a, b, 'difference')).toThrow(/non-manifold|NONMANIFOLD_CONTACT/)
})

it('preserves exact input faces and refuses pinched shells at both sides of a ruled wall', () => {
  for (const [surface, query, inner, outer, point] of [
    [createBrepCylinder(2, 8), intersectSphereCylinder, ball([1, 0, 4], 1), ball([3, 0, 4], 1, true), [2, 0, 4]],
    [createBrepFrustum(2, 8, 8), intersectSphereCone, ball([4, 0, 4.75], 1.25), ball([9, 0, 1], 5), [5, 0, 4]],
  ] as const) {
    for (const operand of [inner, outer]) {
      const r = query(operand, surface)
      const hit = r.components[0]
      if (hit.kind !== 'point') throw Error('missing side support')
      expect(hit).toMatchObject({
        site: 'side',
        point,
        contact: 'tangent',
        multiplicity: 2,
        relation: operand === inner ? 'first_inside_second' : 'external',
      })
      for (const [model, lifts] of [
        [operand, hit.sphereUv],
        [surface, 'coneUv' in hit ? hit.coneUv : hit.cylinderUv],
      ] as const) {
        expect(lifts.length).toBeGreaterThan(0)
        for (const {
          patch,
          uv: [u, v],
        } of lifts) {
          const q = evaluateNurbsSurface(model.faces[patch].surface, u, v).point
          expect(Math.hypot(...q.map((t, k) => t - point[k]))).toBeLessThan(1e-11)
        }
      }
      expect(query(operand, surface, { maxBoxes: r.boxesVisited - 1 })).toMatchObject({
        components: [],
        unresolved: [{ reason: 'budget_exceeded' }],
      })
    }
    expect(combine(inner, surface, 'union')).toEqual(surface)
    expect(combine(surface, inner, 'intersection')).toEqual(inner)
    expect(combine(outer, surface, 'intersection').faces).toHaveLength(0)
    expect(() => combine(outer, surface, 'union')).toThrow(/non-manifold|NONMANIFOLD_CONTACT/)
  }
})
