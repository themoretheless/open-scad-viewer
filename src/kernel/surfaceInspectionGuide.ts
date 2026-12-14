import { createNurbsSurfaceEvaluator, extractNurbsSurfaceIsocurvePoints, type NurbsSurface } from './nurbsSurface'
import type { SurfaceEvidence } from './surfaceInspection'

type Point = [number, number, number]
type Box = [[number, number], [number, number]]
export interface InspectionGuide {
  lines: Point[][]
  witness: Point | null
}
const midpoint = ([a, b]: [number, number]) => a / 2 + b / 2

/** The marker is for display only. Keep the original parameter boxes in the evidence. */
export function surfaceInspectionGuide(surface: NurbsSurface, result: SurfaceEvidence, crossing = 0): InspectionGuide {
  const u = (t: number) =>
    surface.knotsU[surface.degreeU]! * (1 - t) + surface.knotsU[surface.controlPoints.length]! * t
  const v = (t: number) =>
    surface.knotsV[surface.degreeV]! * (1 - t) + surface.knotsV[surface.controlPoints[0]!.length]! * t
  const lines: Point[][] = []
  let pair: [number, number][] | null = null
  if (result.schema === 'nurbs-surface-iso-self-intersection/1') {
    const fixed = result.axis === 0 ? 'v' : 'u'
    const p = fixed === 'u' ? u(result.parameter) : v(result.parameter)
    lines.push(extractNurbsSurfaceIsocurvePoints(surface, fixed, p, 65))
    if (result.crossings[crossing]) pair = result.crossings[crossing]!.parameterBoxes.map(center)
  } else {
    pair = result.witness ?? result.certifiedCrossing?.parameterBoxes.map(center) ?? null
    if (pair) {
      // Choose the parameter separating the two sheets so the viewer sees both fibers.
      const [a, b] = pair as [[number, number], [number, number]]
      const fixed = Math.abs(a[0] - b[0]) >= Math.abs(a[1] - b[1]) ? 'u' : 'v'
      for (const uv of pair)
        lines.push(extractNurbsSurfaceIsocurvePoints(surface, fixed, fixed === 'u' ? u(uv[0]) : v(uv[1]), 49))
    }
  }
  if (!pair?.[0]) return { lines, witness: null }
  const evaluate = createNurbsSurfaceEvaluator(surface)
  try {
    const [a, b] = pair[0]
    return { lines, witness: evaluate(u(a), v(b)).point as Point }
  } finally {
    evaluate.dispose()
  }
}
function center(box: Box): [number, number] {
  return [midpoint(box[0]), midpoint(box[1])]
}
