import { callGeometryRust } from './kernel'
import type { NurbsCurve } from '../nurbsCurve'
import type { NurbsSurface } from '../nurbsSurface'
import type { IntersectionOptions, IntersectionPlane } from './intersections'
import type { Vec3 } from './math3d'

type UV = [number, number]

export interface QuadraticContact<T> {
  first: T
  second: T | null
  /** On a shared knot, the minimum of the positive one-sided orders. */
  multiplicity: number
  /** Maximum parameter error over the complete point or arc on either chart. */
  uvErrorUpper: number
  /** Total image displacement from isolation, approximation and storage, before any numerical evaluation. */
  imageErrorUpper: number
}

export type QuadraticSection =
  | { status: 'unresolved'; permitsTopologyChange: false }
  | {
      status: 'resolved'
      permitsTopologyChange: false
      axis: 'u' | 'v' | 'mixed'
      boxesVisited: number
      points: (QuadraticContact<UV> & { sample: Vec3 })[]
      /** The dependent variable can change at the edge of a regular chart. */
      branches: (QuadraticContact<NurbsCurve> & { axis?: 'u' | 'v' })[]
    }

export type QuadraticContactRequest = {
  surface: NurbsSurface
  options?: IntersectionOptions
} & ({ plane: IntersectionPlane; second?: never } | { second: NurbsSurface; plane?: never })

/** Isolate scalar contacts on one NURBS sheet or two sheets with a
 * certified common projection. Curves can be split across knot lines.
 * Only a resolved report with both arrays empty excludes contact. */
export function quadraticContacts(request: QuadraticContactRequest): QuadraticSection {
  return callGeometryRust('nurbs_quadratic_contacts', request)
}
