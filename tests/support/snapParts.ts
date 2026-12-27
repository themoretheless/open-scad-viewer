import type { SnapGeometry } from '../../src/app/modelingSnaps'
import type { Vec3 } from '../../src/app/directSketchGeometry'
import { evaluateNurbsCurve, type NurbsCurve } from '../../src/kernel/nurbsCurve'

/** Short parts of the exact curves of snap targets, one for each pair of neighbouring breaks. */
export function curveParts({ curves }: SnapGeometry) {
  return curves.flatMap(({ curve, breaks }) => {
    const at = breaks.map(parameter => evaluateNurbsCurve(curve, parameter).point as Vec3)
    return breaks.slice(1).map((end, i) => ({ a: at[i]!, b: at[i + 1]!, curve, start: breaks[i]!, end }))
  })
}
export const middle = (a: Vec3, b: Vec3) => a.map((v, i) => (v + b[i]!) / 2) as Vec3
/** Targets that hold one curve and nothing else. */
export const curveOnly = (curve: NurbsCurve, breaks: number[]): SnapGeometry => ({
  points: [],
  lines: [],
  curves: [{ curve, breaks }],
  arcs: [],
})
