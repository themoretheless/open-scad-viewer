import type { DirectBody } from '../app/directModeling'
import { callGeometryRust } from './geometry/kernel'
import type { SnapGeometry } from '../app/modelingSnaps'

const cache = new WeakMap<DirectBody, SnapGeometry>()
type NativeGeometry = Pick<SnapGeometry, 'points' | 'lines'> & { curves: { edge: number; breaks: number[] }[] }
/** Stable topological targets. Rust owns geometry; this adapter retains curve references and the body cache. */
export function bodySnapGeometry(body: DirectBody): SnapGeometry {
  const cached = cache.get(body)
  if (cached) return cached
  const { points, lines, curves } = callGeometryRust<NativeGeometry>('cad_body_keypoints', {
    mesh: body.mesh,
    brep: body.brep,
  })
  const geometry: SnapGeometry = {
    points,
    lines,
    curves: curves.map(({ edge, breaks }) => {
      const curve = body.brep?.edges[edge]?.curve
      if (!curve) throw new Error('Snap targets name a missing edge of the body')
      return { curve, breaks }
    }),
    arcs: [],
  }
  cache.set(body, geometry)
  return geometry
}
