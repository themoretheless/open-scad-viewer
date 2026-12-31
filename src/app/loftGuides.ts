import type { NurbsCurve } from '../kernel/nurbsCurve'
import type { DirectDocument, DirectSketch, Point2 } from './directModeling'
import { worldPoint } from './directSketchGeometry'
import { curvePoint } from './sketchCurveGeometry'

type Places = readonly (readonly number[])[]

/** A Bézier span; weights only where it is part of a circle or an ellipse. */
const span = (points: Places, plane: DirectSketch['plane'], weights?: number[]): NurbsCurve => ({
  degree: points.length - 1,
  knots: [...points.map(() => 0), ...points.map(() => 1)],
  controlPoints: points.map(p => worldPoint([...p], plane)),
  weights: weights ?? points.map(() => 1),
  periodic: false,
})

function sketchGuide({ analytic, editablePath, points, plane }: DirectSketch): NurbsCurve[] {
  if (analytic) {
    const count = Math.ceil(Math.abs(analytic.sweep) / 90),
      step = analytic.sweep / count,
      weight = Math.cos((step * Math.PI) / 360)
    return Array.from({ length: count }, (_, i) => {
      const at = (share: number) => curvePoint(analytic, analytic.start + (i + share) * step)
      const outer = at(0.5).map((x, k) => analytic.center[k]! + (x - analytic.center[k]!) / weight)
      return span([at(0), outer, at(1)], plane, [1, weight, 1])
    })
  }
  if (editablePath) {
    let from: Point2 = [...editablePath.start]
    return editablePath.segments.map(s => {
      const curve = span(s.type === 'cubic' ? [from, s.c1, s.c2, s.to] : [from, s.to], plane)
      from = [...s.to]
      return curve
    })
  }
  return points.slice(1).map((p, i) => span([points[i]!, p], plane))
}

/** Closed sketches are the sections of a loft, in order. Open sketches and curves are its guides. */
export function loftInputs(document: DirectDocument, ids: string[]): { sections: string[]; guides: NurbsCurve[][] } {
  const sections: string[] = [],
    guides: NurbsCurve[][] = []
  for (const id of ids) {
    const curve = document.curves?.find(c => c.id === id)?.curve
    const sketch = document.sketches.find(s => s.id === id)
    if (curve) guides.push([{ ...curve, controlPoints: curve.controlPoints.map(p => [p[0]!, p[1]!, p[2] ?? 0]) }])
    else if (sketch && !sketch.closed) guides.push(sketchGuide(sketch))
    else sections.push(id)
  }
  return { sections, guides }
}
