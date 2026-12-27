import type { DirectSketch } from '../app/directModeling'
import type { MainSolidJob } from './mainSolidProtocol'
import type { SnapGeometry } from '../app/modelingSnaps'
import { SolidGeometryDisplayQueue } from './solidGeometryDisplayQueue'
const geometryWeight = (g: SnapGeometry) =>
  g.points.length * 80 +
  g.lines.length * 96 +
  g.arcs.length * 96 +
  g.curves.reduce(
    (sum, { curve, breaks }) =>
      sum + 128 + curve.controlPoints.length * 80 + (curve.knots.length + curve.weights.length + breaks.length) * 8,
    0,
  )
type Job = Extract<MainSolidJob, { kind: 'sketchSnaps' }>
/** Local targets depend on geometry, not the sketch name, placement or selection. */
export const sketchSnapKey = (sketch: DirectSketch) =>
  JSON.stringify({
    points: sketch.points,
    closed: sketch.closed,
    analytic: sketch.analytic,
    retainedProfile: sketch.retainedProfile,
  })
export class SolidSketchSnapPreparation extends SolidGeometryDisplayQueue<DirectSketch, SnapGeometry, Job> {
  constructor(
    port: { run(job: Job): Promise<SnapGeometry>; cancel(): void },
    maxEntries = 256,
    maxWeight = 64_000_000,
  ) {
    super(port, sketchSnapKey, sketch => ({ kind: 'sketchSnaps', sketch }), geometryWeight, maxEntries, maxWeight)
  }
}
