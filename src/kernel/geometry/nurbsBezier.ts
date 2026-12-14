import { callGeometryRust } from './kernel'
import type { NurbsCurve } from '../nurbsCurve'
import type { NurbsSurface } from '../nurbsSurface'
import type { StepSplineSet } from '../cadStepSplines'

export type BezierQuery = { kind: 'curve'; curve: NurbsCurve } | { kind: 'surface'; surface: NurbsSurface }
export type BezierOperator = {
  /** Index among nonempty spans, as opposed to an expanded knot index. */
  index: number
  span: [number, number]
  /** Global control column corresponding to matrix[*][0]. */
  first: number
  /** Left multiplication on homogeneous poles. */
  matrix: number[][]
}

export type BezierPage<Q extends BezierQuery = BezierQuery> = {
  geometry: Extract<StepSplineSet, { kind: `${Q['kind']}s` }>
  shape: [number, number]
  offset: number
  total: number
  next: number | null
  u: BezierOperator[]
  v: BezierOperator[]
}

/** Extract rational Bézier elements in the natural parameters. V varies
 * fastest. Curves have shape [count, 1] and use only the U operators.
 * Use next to request the next page. 2D curves stay 2D. */
export function extractNurbsBezier<Q extends BezierQuery>(query: Q, offset = 0, maxElements = 32): BezierPage<Q> {
  const page = callGeometryRust<BezierPage>('nurbs_extract_bezier', { query, offset, maxElements })
  const geometry = page.geometry
  const count = geometry.kind === 'curves' ? geometry.curves.length : geometry.surfaces.length
  const end = offset + count
  if (
    geometry.kind !== query.kind + 's' ||
    page.offset !== offset ||
    count < 1 ||
    count > maxElements ||
    page.total !== page.shape[0] * page.shape[1] ||
    end > page.total ||
    page.next !== (end === page.total ? null : end)
  )
    throw Error('Invalid Bézier extraction page')
  return page as BezierPage<Q>
}
