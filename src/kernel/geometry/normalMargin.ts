import type { NurbsSurface } from '../nurbsSurface'
import { callGeometryRust } from './kernel'

export type NormalMarginReport = {
  schema: 'nurbs-normal-margin/1'
  cells: number
  maxCells: number
  /** Proven constant clamped boundaries in U-min, U-max, V-min, V-max order. */
  collapsed: [boolean, boolean, boolean, boolean]
  permitsTopologyChange: false
} & (
  | { status: 'regular'; lowerBound: number; reducedLowerBound: number }
  | { status: 'regular-away-from-poles'; lowerBound: 0; reducedLowerBound: number }
  | { status: 'unresolved'; lowerBound: null; reducedLowerBound: null }
)

/**
 * Lower bound for |Su × Sv| in the supplied parameterization over each
 * original span. The reduced bound factors out normalized linear distances to
 * collapsed sides. This local test doesn't establish smooth joins or injectivity.
 */
export const normalMargin = (surface: NurbsSurface, maxCells = 10000): NormalMarginReport =>
  callGeometryRust('nurbs_normal_margin', { surface, maxCells })
