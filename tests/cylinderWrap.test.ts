import { beforeAll, describe, expect, it } from 'vitest'
import { applyDirectExtrusionProfile, type DirectExtrusionOptions } from '../src/app/directExtrusion'
import { solidTopology } from '../src/app/directSolidTools'
import { sampleCurve, type AnalyticCurve, type SketchPlane } from '../src/app/directSketchGeometry'
import { extrudeSketchBrep, parseDirectDocument, type DirectBody, type DirectSketch } from '../src/app/directModeling'
import {
  analyzeNurbsBrep,
  booleanNurbsBrep,
  createBrepCylinder,
  extrudeBrepCurves,
  tessellateNurbsBrep,
} from '../src/kernel/geometry/brep'
import { presentKernelError } from '../src/i18n/kernelErrors'
import { projectSolidFaceToPlane } from '../src/kernel/solidFaceSketch'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'

// A sheet along the axis of the cylinder, in front of it.
const plane: SketchPlane = { origin: [0, -30, 0], u: [1, 0, 0], v: [0, 0, 1] }
const rectangle = (id: string, x: number, y: number, w: number, h: number) => ({
  id,
  name: id,
  closed: true,
  plane,
  points: [
    [x, y],
    [x + w, y],
    [x + w, y + h],
    [x, y + h],
  ],
})
const build = (sketches: unknown[], options: Partial<DirectExtrusionOptions> = {}) => {
  const brep = createBrepCylinder(10, 20),
    mesh = tessellateNurbsBrep(brep, 8)
  const document = parseDirectDocument(
    JSON.stringify({
      version: 1,
      bodies: [{ id: 'rod', name: 'rod', brep, mesh: { positions: [...mesh.positions], indices: [...mesh.indices] } }],
      sketches,
    }),
  )
  return applyDirectExtrusionProfile(document, {
    sketchIds: (sketches as DirectSketch[]).map(s => s.id),
    height: 2,
    offset: 0,
    operation: 'new',
    targetId: '',
    wrapId: 'rod',
    id: 'relief',
    ...options,
  })
}
describe('a sketch wrapped on a cylinder', () => {
  beforeAll(warmGeometryKernel)
  it('keeps the size of a frame and leaves the cylinder alone', () => {
    const next = build([rectangle('frame', -20, 5, 40, 10), rectangle('window', -15, 7, 30, 6)])
    const relief = next.bodies.find(b => b.id === 'relief')!
    expect(next.bodies).toHaveLength(2)
    expect(analyzeNurbsBrep(relief.brep!).signedVolumeMm3).toBeCloseTo((220 * (12 ** 2 - 10 ** 2)) / 20, 3)
    const far = relief.brep!.vertices.map(v => Math.hypot(v.point[0], v.point[1]))
    expect(Math.min(...far)).toBeCloseTo(10, 6)
    expect(Math.max(...far)).toBeCloseTo(12, 6)
  })
  it('becomes a part of the wall or is cut out of it', () => {
    const frame = [rectangle('frame', -20, 5, 40, 10), rectangle('window', -15, 7, 30, 6)]
    const before = 2000 * Math.PI
    for (const [operation, height, area] of [
      ['union', 2, 12 ** 2 - 10 ** 2],
      ['difference', -1, 9 ** 2 - 10 ** 2],
    ] as const) {
      const next = build(frame, { operation, height, targetId: 'rod' })
      expect(next.bodies).toHaveLength(1)
      const [rod] = next.bodies
      expect(rod!.brep!.bodies).toHaveLength(1)
      expect(analyzeNurbsBrep(rod!.brep!).signedVolumeMm3 - before).toBeCloseTo((220 * area) / 20, 2)
    }
    let refusal: unknown
    try {
      build([rectangle('tall', 0, 15, 5, 10)], { operation: 'union', targetId: 'rod' })
    } catch (error) {
      refusal = error
    }
    expect(presentKernelError(refusal, 'ru').message).toMatch(/задевает её край/)
  })
  it('rolls a drilled wall out on the plane with its lengths', () => {
    const plain = createBrepCylinder(10, 20)
    const circle: AnalyticCurve = { kind: 'circle', center: [4, 10], radius: 3, start: 0, sweep: 360 }
    const drill = extrudeSketchBrep({ closed: true, plane, points: sampleCurve(circle), analytic: circle }, -60)
    const brep = booleanNurbsBrep(plain, drill, 'difference')
    const mesh = tessellateNurbsBrep(brep, 8)
    const body = { id: 'pipe', name: 'pipe', brep, mesh } as unknown as DirectBody
    const curved = solidTopology(mesh).faces.findIndex(f => {
      const p = f.triangles.flatMap(t => [0, 1, 2].map(i => mesh.indices[t * 3 + i]! * 3))
      return p.every(i => Math.abs(Math.hypot(mesh.positions[i]!, mesh.positions[i + 1]!) - 10) < 1e-6)
    })
    const [flat] = projectSolidFaceToPlane(body, curved, plane)
    // Two mouths of the through hole in the full turn of the wall.
    expect(flat!.retainedProfile!.loops).toHaveLength(3)
    const xs = flat!.points.map(p => p[0])
    expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(20 * Math.PI, 5)
    const flatten = extrudeBrepCurves(flat!.retainedProfile!.loops, 0, 1)
    const wall = analyzeNurbsBrep(flatten).signedVolumeMm3
    // Arc between the walls of the drill over its height 3 sin t.
    let mouth = 0
    for (let i = 0; i < 400; i++) {
      const half = 3 * Math.cos(((i + 0.5) * Math.PI) / 400 - Math.PI / 2)
      mouth += (10 * (Math.asin((4 + half) / 10) - Math.asin((4 - half) / 10)) * half * Math.PI) / 400
    }
    expect(wall).toBeCloseTo(400 * Math.PI - 2 * mouth, 2)
  })
  it('refuses a drawing wider than a turn and a sheet across the axis', () => {
    let refusal: unknown
    try {
      build([rectangle('wide', 0, 0, 70, 5)])
    } catch (error) {
      refusal = error
    }
    expect(presentKernelError(refusal, 'ru').message).toMatch(/сам на себя в -?[\d.]+ мм по окружности/)
    const flat = { ...rectangle('flat', 0, 0, 5, 5), plane: { origin: [0, 0, 30], u: [1, 0, 0], v: [0, 1, 0] } }
    expect(() => build([flat])).toThrow(/no cylindrical face/)
    expect(() => build([rectangle('lost', 0, 0, 5, 5)], { wrapId: 'gone' })).toThrow(/target body/)
  })
})
