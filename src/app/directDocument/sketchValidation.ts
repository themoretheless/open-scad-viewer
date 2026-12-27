import { validateBrepProfile } from '../../kernel/geometry/brepProfile'
import { sketchDimensions } from '../directDimensions'
import { dot3, sampleCurve, type SketchPlane } from '../directSketchGeometry'
import { withEditableSketchPath } from '../editableSketchPath'
import { withRetainedProfile } from '../retainedSketchProfile'
import { validateSketchConstraints } from '../sketchConstraints'
import { validateSlotDefinition } from '../sketchPrimitives'
import { isPoint } from './coordinates'
import type { DirectSketch } from './model'

/** Recomputes the points of a sketch from the exact curves that define it. */
function restoreDefinition(s: DirectSketch) {
  if (s.editablePath !== undefined) Object.assign(s, withEditableSketchPath(s, s.editablePath))
  if (s.slot !== undefined) {
    if (!s.retainedProfile) throw Error('A slot definition needs an exact slot profile.')
    validateSlotDefinition(s.slot)
  }
  if (s.retainedProfile) {
    if (s.analytic || s.constraints?.length || (s.editablePath && s.dimensions?.length))
      throw Error('Retained profiles cannot carry polygon constraints or a second analytic definition.')
    const profile = validateBrepProfile(s.retainedProfile.loops, 'material-left', s.retainedProfile.toleranceMm)
    const next = withRetainedProfile(s, profile)
    Object.assign(s, next)
    if (!next.slot) delete s.slot
  }
  if (s.analytic) {
    s.points = sampleCurve(s.analytic)
    s.closed = s.analytic.kind === 'circle'
  }
}

function checkPlane({ origin, u, v }: SketchPlane) {
  if (
    ![origin, u, v].every(p => isPoint(p, 3)) ||
    Math.abs(dot3(u, u) - 1) > 1e-6 ||
    Math.abs(dot3(v, v) - 1) > 1e-6 ||
    Math.abs(dot3(u, v)) > 1e-6
  )
    throw new Error('Invalid sketch workplane.')
}

function checkDimensions(s: DirectSketch) {
  if (!Array.isArray(s.dimensions)) throw Error('Invalid sketch dimensions.')
  for (const dim of s.dimensions) {
    if (!dim || typeof dim !== 'object' || !('expression' in dim) || dim.expression === undefined) continue
    if (typeof dim.expression !== 'string' || !dim.expression.trim() || dim.expression.length > 256)
      throw Error('Invalid sketch dimension expression.')
  }
  sketchDimensions(s)
}

export function validateSketch(s: DirectSketch): void {
  if (s.supportBodyId !== undefined && (typeof s.supportBodyId !== 'string' || s.supportBodyId.length > 200))
    throw new Error('Invalid sketch support body.')
  restoreDefinition(s)
  if (s.plane) checkPlane(s.plane)
  if (
    typeof s.closed !== 'boolean' ||
    !Array.isArray(s.points) ||
    s.points.length < 2 ||
    s.points.length > (s.retainedProfile || s.editablePath ? 8192 : 512) ||
    (s.closed && s.points.length < 3) ||
    !s.points.every(p => isPoint(p, 2))
  )
    throw new Error('Invalid sketch.')
  if (s.dimensions !== undefined) checkDimensions(s)
  validateSketchConstraints(s)
}
