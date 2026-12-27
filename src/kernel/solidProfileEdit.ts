import { isRound } from '../app/sketchCurveGeometry'
import { parseDirectDocument, type DirectDocument } from '../app/directModeling'
import { combineSketchProfiles, selectSketchProfileRegions } from '../app/retainedSketchProfile'
import { offsetSketch, extendSketch, sampleCurve, xyPlane } from '../app/directSketchGeometry'
import { stringifyMeshJson } from '../exchange/meshJson'
import { carryCoincidentConstraints } from '../app/sketchCurveConstraints'
export type SolidProfileEditOperation =
  'profile-union' | 'profile-difference' | 'profile-intersection' | 'profile-xor' | 'offset' | 'extend' | 'curve'
export interface SolidProfileEditOptions {
  operation: SolidProfileEditOperation
  id: string
  inputs: string[]
  distance: number
  end: 'start' | 'end'
  cx: number
  cy: number
  radius: number
  start: number
  sweep: number
  /** Second radius and turn of an ellipse arc. */
  radiusB?: number
  rotation?: number
  /** Region indexes of the Boolean result to drop before committing; empty keeps every region. */
  profileExcludedRegions?: number[]
}
export function isSolidProfileEdit(operation: unknown): operation is SolidProfileEditOperation {
  return [
    'profile-union',
    'profile-difference',
    'profile-intersection',
    'profile-xor',
    'offset',
    'extend',
    'curve',
  ].includes(String(operation))
}
/** Produce a complete candidate document without mutating the worker request. */
export function applySolidProfileEdit(document: DirectDocument, p: SolidProfileEditOptions): DirectDocument {
  const d = parseDirectDocument(stringifyMeshJson(document))
  if (p.operation.startsWith('profile-')) {
    const sketches = p.inputs.map(id => {
      const sketch = d.sketches.find(s => s.id === id)
      if (!sketch) throw Error('Profile input no longer exists.')
      return sketch
    })
    const operation =
      p.operation === 'profile-union'
        ? 'union'
        : p.operation === 'profile-difference'
          ? 'difference'
          : p.operation === 'profile-xor'
            ? 'xor'
            : 'intersection'
    const result = selectSketchProfileRegions(
      combineSketchProfiles(sketches, operation),
      p.profileExcludedRegions ?? [],
    )
    d.sketches = d.sketches.filter(s => !p.inputs.includes(s.id)).concat(result)
  } else {
    const index = d.sketches.findIndex(s => s.id === p.id),
      sketch = d.sketches[index]
    if (!sketch) throw Error('Select an existing sketch.')
    if (p.operation === 'offset')
      d.sketches[index] = carryCoincidentConstraints(sketch, offsetSketch(sketch, p.distance), d.sketches)
    else if (p.operation === 'extend') {
      const plane = sketch.plane ?? xyPlane()
      // Coincident vertices of the extended polyline are pinned to their targets again, or the edit is refused.
      d.sketches[index] = carryCoincidentConstraints(
        sketch,
        extendSketch(
          sketch,
          p.end,
          d.sketches.filter(s => {
            const other = s.plane ?? xyPlane()
            return [plane.origin, plane.u, plane.v].every((a, i) =>
              a.every((x, j) => Math.abs(x - [other.origin, other.u, other.v][i]![j]!) < 1e-7),
            )
          }),
        ),
        d.sketches,
      )
    } else if (p.operation === 'curve') {
      if (!sketch.analytic) throw Error('Select an analytic circle or arc.')
      const placed = { center: [p.cx, p.cy] as [number, number], start: p.start, sweep: p.sweep }
      sketch.analytic = isRound(sketch.analytic)
        ? { ...sketch.analytic, ...placed, radius: p.radius }
        : {
            ...sketch.analytic,
            ...placed,
            radiusA: p.radius,
            radiusB: p.radiusB ?? sketch.analytic.radiusB,
            rotation: p.rotation ?? sketch.analytic.rotation,
          }
      sketch.points = sampleCurve(sketch.analytic)
      delete sketch.dimensions
    } else throw Error('Unsupported profile edit.')
  }
  return parseDirectDocument(stringifyMeshJson(d))
}
