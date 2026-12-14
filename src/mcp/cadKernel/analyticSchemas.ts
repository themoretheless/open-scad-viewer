import { z } from 'zod/v4'
import { index, positive, scalar, vec2, vec3 } from './primitives'

const direction = vec3.refine(v => v.some(x => x !== 0), 'Expected a nonzero direction')
const range = vec2.refine(([lo, hi]) => lo < hi, 'Expected increasing bounds')
const sphere = z.strictObject({ kind: z.literal('sphere'), center: vec3, radius: positive })
const cylinder = z.strictObject({
  kind: z.literal('cylinder'),
  origin: vec3,
  axis: direction,
  radius: positive,
  heights: range,
})
const cone = z.strictObject({
  kind: z.literal('cone'),
  apex: vec3,
  axis: direction,
  radius: positive,
  height: positive,
})
const torus = z.strictObject({
  kind: z.literal('torus'),
  center: vec3,
  axis: direction,
  major: positive,
  minor: positive,
})
export const analyticCarrier = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('plane'), normal: direction, offset: scalar }),
  sphere,
  cylinder.omit({ heights: true }),
  z.strictObject({ kind: z.literal('cone'), apex: vec3, axis: direction, halfAngleRad: positive.lt(Math.PI / 2) }),
  torus,
])

export const analyticShape = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('plane'), normal: direction, offset: scalar }),
  sphere,
  cylinder,
  cone,
  torus,
])
const base = { origin: vec3, axis: direction, height: positive }
const frustum = z.strictObject({
  kind: z.literal('frustum'),
  ...base,
  bottomRadius: scalar.nonnegative(),
  topRadius: scalar.nonnegative(),
})
export const wallPrimitive = z.discriminatedUnion('kind', [cylinder, cone, frustum])
export const gearPrimitive = z.strictObject({
  kind: z.literal('gear'),
  teeth: index.min(3).max(256),
  module: positive,
  height: positive,
  pressureAngle: positive.optional(),
  helixAngle: scalar.optional(),
  herringbone: z.boolean().optional(),
  bore: scalar.nonnegative().optional(),
  internal: z.boolean().optional(),
  rimWidth: positive.optional(),
  clearance: scalar.nonnegative().optional(),
  backlash: scalar.nonnegative().optional(),
})
export const solidPrimitive = z.discriminatedUnion('kind', [
  sphere.extend({ poleCharts: z.boolean().optional() }),
  cylinder,
  cone,
  torus,
  frustum,
  gearPrimitive,
  z.strictObject({ kind: z.literal('tube'), ...base, outerRadius: positive, innerRadius: positive }),
])
export const analyticSamples = z.array(vec2).max(1024).default([])
const side = z.union([z.literal(-1), z.literal(1)])
const profile = z.tuple([scalar, scalar, scalar, scalar])
const generators = z.tuple([scalar.int().min(-1).max(1), scalar.int().min(-1).max(1)])
const multiplicity = z.union([z.literal(1), z.literal(2)])
const frame = { origin: vec3, axis: direction }
const component = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('empty') }),
  z.object({ kind: z.literal('infiniteLine'), origin: vec3, direction, multiplicity }),
  z.object({ kind: z.literal('coincidentPlane'), origin: vec3, normal: direction }),
  z.object({ kind: z.literal('coincidentSphere'), center: vec3, radius: positive }),
  z.object({ kind: z.literal('coincidentTorus'), center: vec3, axis: direction, major: positive, minor: positive }),
  z.object({
    kind: z.literal('generatorArc'),
    apex: vec3,
    axis: direction,
    radial: direction,
    slope: positive,
    interval: range,
    hemisphere: side,
    branch: side,
    a: vec3,
    b: vec3,
    c: scalar,
    endpoints: z.tuple([vec3, vec3]),
    multiplicity,
  }),
  z.object({
    kind: z.literal('revolutionArc'),
    ...frame,
    radial: direction,
    separation: positive,
    profiles: z.tuple([profile, profile]),
    heights: range,
    generators,
    zeroMasks: z.tuple([index, index]),
    side: scalar.int().min(-1).max(1),
    multiplicity,
  }),
  z.object({
    kind: z.literal('point'),
    point: vec3,
    contact: z.enum(['tangent', 'transverse', 'boundary']),
    multiplicity,
  }),
  z.object({ kind: z.literal('line'), start: vec3, end: vec3, multiplicity }),
  z.object({ kind: z.literal('circle'), center: vec3, normal: direction, radius: positive, multiplicity }),
  z.object({ kind: z.literal('ellipse'), center: vec3, major: vec3, minor: vec3, multiplicity }),
  z.object({ kind: z.literal('coincidentBand'), ...frame, heights: range, radii: vec2 }),
  z.object({
    kind: z.literal('axialArc'),
    ...frame,
    radial: direction,
    radius: vec2,
    x: vec3,
    side,
    heights: range,
    generators,
    multiplicity,
  }),
  z.object({
    kind: z.literal('torusArc'),
    center: vec3,
    axis: direction,
    radial: direction,
    major: positive,
    minor: positive,
    x: vec2,
    side,
    angles: range,
    generators,
    multiplicity,
  }),
  z.object({
    kind: z.literal('crossedCylinderArc'),
    ...frame,
    normal: direction,
    direction,
    sine: positive,
    cosine: scalar,
    separation: scalar,
    radii: vec2,
    sides: z.tuple([side, side]),
    interval: range,
    zeroMasks: z.tuple([index, index]),
    multiplicity,
  }),
])
export const analyticOutput = z.object({
  report: z.object({
    components: z.array(component),
    unresolved: z.array(z.object({ reason: z.string(), parameterBox: z.array(scalar) })),
    coverage: z.enum(['complete', 'incomplete', 'numerically_resolved']),
    evidence: z.string(),
    boxesVisited: index,
    bernsteinExcluded: index,
    permitsTopologyChange: z.literal(false),
  }),
  points: z.array(z.array(vec3)),
})
