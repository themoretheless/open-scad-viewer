import { DirectInputError } from '../i18n/kernelErrors'
import { parseDirectDocument, type DirectDocument, type DirectBody } from '../app/directModeling'
import { directExtrusionTargets, type DirectExtrusionOperation } from '../app/directExtrusion'
import { stringifyMeshJson } from '../exchange/meshJson'
import { reverseNurbsCurve, type NurbsCurve } from './nurbsCurve'
import { buildSmoothSweepToolBrep, DEFAULT_SWEEP_PATH_TOLERANCE_MM, type SweepGuide } from './solidSweepSmoothPath'
import type { SweepGuideReport } from './sweepGuide'
import {
  booleanNurbsBrep,
  createMiterBrepProfileBody,
  createPathSweepBrep,
  createProgressiveMiterBrepProfileBody,
  tessellateNurbsBrep,
  type NurbsBrep,
} from './geometry/brep'

/** Sweep result step (C9): keep the open surface, or close the profile into a solid and combine it. */
export type SweepResultMode = 'surface' | DirectExtrusionOperation
export interface SolidSweepBodyOptions {
  profileId: string
  pathId: string
  reversed?: boolean[]
  operation: DirectExtrusionOperation
  targetId: string
  targetIds?: string[]
  id: string
  name: string
  tessellation?: number
  /** Chordal tolerance for sampling a smooth (arc, circle, spline) path, in mm. */
  pathTolerance?: number
  /** Turn of the profile about the path from start to end, in degrees; positive is right-handed. */
  twist?: number
  /** Curve the profile faces while it travels; it takes the place of the twist. */
  guideId?: string
  /** The profile also grows with the distance to the guide. */
  guideScaled?: boolean
  /** Hollow body with walls of this thickness, in mm; zero gives a full one. */
  wall?: number
}

/** Most turns one sweep may make, in degrees. */
export const MAX_SWEEP_TWIST_DEGREES = 3600

const lift = (p: readonly number[]): [number, number, number] => [p[0] ?? 0, p[1] ?? 0, p[2] ?? 0]
const sub = (a: readonly number[], b: readonly number[]) => [a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!]
const cross = (a: readonly number[], b: readonly number[]): [number, number, number] => [
  a[1]! * b[2]! - a[2]! * b[1]!,
  a[2]! * b[0]! - a[0]! * b[2]!,
  a[0]! * b[1]! - a[1]! * b[0]!,
]

function curveById(document: DirectDocument, id: string, reversed: boolean): NurbsCurve {
  const item = document.curves?.find(c => c.id === id)
  if (!item) throw new DirectInputError('DIRECT_CURVE_MISSING', 'Curve missing. Choose inputs again.', undefined, [id])
  return reversed ? reverseNurbsCurve(item.curve) : item.curve
}

/**
 * Solid sweep tool: the closed profile is carried along a polyline path with mitred stations
 * and capped at both ends. A path of lines and arcs that join smoothly gives exact walls;
 * splines, and curved paths with a twist or a guide, go through `buildSmoothSweepToolBrep`.
 * The profile stays where it was drawn and must lie in the plane normal to the path start.
 * A twisted polyline sweep is refined by the kernel until its walls are proved to stay within
 * the path tolerance.
 */
export function buildSweepToolBrep(
  document: DirectDocument,
  options: Pick<
    SolidSweepBodyOptions,
    'profileId' | 'pathId' | 'reversed' | 'pathTolerance' | 'twist' | 'guideId' | 'guideScaled' | 'wall'
  >,
  onGuide?: (report: SweepGuideReport) => void,
): NurbsBrep {
  if (options.profileId === options.pathId)
    throw new DirectInputError('DIRECT_CURVES_DISTINCT', 'Choose distinct curves.', undefined, [options.profileId])
  if (options.guideId && (options.guideId === options.profileId || options.guideId === options.pathId))
    throw new DirectInputError('DIRECT_CURVES_DISTINCT', 'Choose distinct curves.', undefined, [options.guideId])
  const twist = options.guideId ? 0 : (options.twist ?? 0)
  if (!(Math.abs(twist) <= MAX_SWEEP_TWIST_DEGREES))
    throw new DirectInputError('DIRECT_SWEEP_TWIST', 'The twist must be between -3600° and 3600°.', 'sweepTwist', [
      options.pathId,
    ])
  const profile = curveById(document, options.profileId, !!options.reversed?.[0])
  const path = curveById(document, options.pathId, !!options.reversed?.[1])
  const ends = [profile.controlPoints[0], profile.controlPoints.at(-1)].map(p => lift(p ?? []))
  if (!profile.periodic && Math.hypot(...sub(ends[0]!, ends[1]!)) > 1e-7)
    throw new DirectInputError('DIRECT_SURFACE_INPUTS', 'A solid sweep needs a closed profile curve.', undefined, [
      options.profileId,
    ])
  if (!((options.pathTolerance ?? DEFAULT_SWEEP_PATH_TOLERANCE_MM) > 0))
    throw new DirectInputError('DIRECT_SWEEP_PATH', 'The path tolerance must be positive.', undefined, [options.pathId])
  const wall = options.wall ?? 0
  const exact = exactSweep(profile, path, wall, [options.profileId, options.pathId], !twist && !options.guideId)
  if (exact) return exact
  // C9: spline paths are sampled to a chordal tolerance and the profile is
  // carried along them with a rotation-minimizing frame.
  const smooth = (guide?: SweepGuide) =>
    buildSmoothSweepToolBrep(profile, path, [options.profileId, options.pathId], options.pathTolerance, twist, guide)
  if (options.guideId) {
    if (path.degree === 1 && path.controlPoints.length > 2)
      throw new DirectInputError(
        'DIRECT_SWEEP_GUIDE_PATH',
        'A guide needs a straight or smooth path without corners.',
        undefined,
        [options.pathId],
      )
    return smooth({
      curve: curveById(document, options.guideId, false),
      scaled: !!options.guideScaled,
      ...(onGuide ? { report: onGuide } : {}),
    })
  }
  if (path.degree !== 1 || path.periodic) return smooth()
  const points = path.controlPoints
    .map(lift)
    .filter((p, i, all) => i === 0 || Math.hypot(...sub(p, all[i - 1]!)) > 1e-9)
  if (points.length < 2)
    throw new DirectInputError('DIRECT_SURFACE_INPUTS', 'The sweep path needs two distinct points.', undefined, [
      options.pathId,
    ])
  const tangent = sub(points[1]!, points[0]!),
    axis = [0, 1, 2].reduce((m, i) => (Math.abs(tangent[i]!) < Math.abs(tangent[m]!) ? i : m), 0)
  const normal = cross(
    tangent,
    [0, 1, 2].map(i => (i === axis ? 1 : 0)),
  )
  const loop = { ...profile, controlPoints: profile.controlPoints.map(lift) }
  try {
    if (!twist) return createMiterBrepProfileBody([[loop]], points, normal, 4).model
    const law = (from: number, to: number) => ({ degree: 1, knots: [0, 0, 1, 1], values: [from, to], weights: [1, 1] })
    return createProgressiveMiterBrepProfileBody([[loop]], points, law(1, 1), law(0, twist), {
      normal,
      miterLimit: 4,
      maxSteps: 1024,
      maxDeviation: options.pathTolerance ?? DEFAULT_SWEEP_PATH_TOLERANCE_MM,
    }).model
  } catch (error) {
    if (String(error).includes('normal plane'))
      throw new DirectInputError(
        'DIRECT_SURFACE_INPUTS',
        'The profile must lie in the plane normal to the first path segment.',
        undefined,
        [options.profileId, options.pathId],
      )
    if (twist)
      throw new DirectInputError('DIRECT_SWEEP_TWIST', String(error), 'sweepTwist', [options.profileId, options.pathId])
    throw error
  }
}

/** The exact body along lines and arcs, or nothing where the other ways of sweeping are needed. */
function exactSweep(
  profile: NurbsCurve,
  path: NurbsCurve,
  wall: number,
  ids: [string, string],
  plain: boolean,
): NurbsBrep | null {
  const refuse = (message: string) => new DirectInputError('DIRECT_SWEEP_WALL', message, 'sweepWall', ids)
  if (!(wall >= 0)) throw refuse('The wall thickness must be positive.')
  if (!plain) {
    if (wall) throw refuse('A wall thickness cannot be combined with a twist or a guide.')
    return null
  }
  if (!wall && path.degree === 1 && !path.periodic) return null
  try {
    return createPathSweepBrep([[profile]], [path], wall || undefined)
  } catch (error) {
    const text = error instanceof Error ? error.message : String(error)
    if (text.includes('not made of straight lines')) {
      if (wall) throw refuse('Walls of a given thickness need a path of lines and arcs that join smoothly.')
      return null
    }
    if (/centre of a bend|cross itself|comes back turned/.test(text))
      throw new DirectInputError('DIRECT_SWEEP_PATH', text, undefined, [ids[1]])
    if (text.includes('plane across'))
      throw new DirectInputError(
        'DIRECT_SURFACE_INPUTS',
        'The profile must lie in the plane normal to the path at its start.',
        undefined,
        ids,
      )
    if (wall) throw refuse(text)
    return null
  }
}

function sweepBody(
  document: DirectDocument,
  tool: NurbsBrep,
  options: SolidSweepBodyOptions,
  targetId: string,
): DirectBody | null {
  const target = document.bodies.find(b => b.id === targetId)
  if (options.operation !== 'new' && !target)
    throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.', undefined, [targetId])
  if (options.operation !== 'new' && !target!.brep)
    throw new DirectInputError('DIRECT_TARGET_BODY', 'Sweep Boolean requires an authored B-rep target.', undefined, [
      targetId,
    ])
  const brep = options.operation === 'new' ? tool : booleanNurbsBrep(target!.brep!, tool, options.operation)
  if (!brep.bodies.length) return null
  const mesh = tessellateNurbsBrep(brep, options.tessellation ?? 24)
  return {
    ...(options.operation === 'new' ? { id: options.id, name: options.name } : target!),
    brep,
    mesh: { positions: mesh.positions, indices: mesh.indices },
  }
}

/**
 * One result for preview and commit. Each target is combined independently with the same
 * tool and every target is computed before the document changes, so a refusal on any target
 * leaves all bodies intact. Empty results remove the target.
 */
export function applySolidSweepBody(
  document: DirectDocument,
  options: SolidSweepBodyOptions,
  onGuide?: (report: SweepGuideReport) => void,
): DirectDocument {
  const targets = directExtrusionTargets(options)
  const tool = buildSweepToolBrep(document, options, onGuide)
  if (options.operation === 'new') {
    const body = sweepBody(document, tool, options, '')
    return parseDirectDocument(
      stringifyMeshJson({ ...document, bodies: [...document.bodies, ...(body ? [body] : [])] }),
    )
  }
  const results = new Map(targets.map(id => [id, sweepBody(document, tool, options, id)] as const))
  const bodies = document.bodies.flatMap(b => {
    if (!results.has(b.id)) return [b]
    const next = results.get(b.id)
    return next ? [next] : []
  })
  return parseDirectDocument(stringifyMeshJson({ ...document, bodies }))
}
