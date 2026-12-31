import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { loftInputs } from '../src/app/loftGuides'
import type { DirectDocument, DirectSketch } from '../src/app/directModeling'
import { applySolidSceneEdit } from '../src/kernel/solidSceneEdit'
import { analyzeNurbsBrep, createProfileBrepLoft, inspectNurbsBrep } from '../src/kernel/geometry/brep'
import { evaluateNurbsCurve } from '../src/kernel/nurbsCurve'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { parseOpenSCAD } from '../src/language/openscadParser'

const circle = (id: string, radius: number, z: number): DirectSketch => ({
  id,
  name: id,
  closed: true,
  points: [],
  analytic: { kind: 'circle', center: [0, 0], radius, start: 0, sweep: 360 },
  plane: { origin: [0, 0, z], u: [1, 0, 0], v: [0, 1, 0] },
})
/** Upright plane through the axis. */
const upright = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 0, 1] } as DirectSketch['plane']
const guide = (id: string, side: 1 | -1): DirectSketch => ({
  id,
  name: id,
  closed: false,
  points: [
    [side * 10, 0],
    [side * 10, 20],
  ],
  // Bulges by 0.75 of the distance of the inner control points.
  editablePath: {
    closed: false,
    start: [side * 10, 0],
    segments: [{ type: 'cubic', c1: [side * 14, 6], c2: [side * 14, 14], to: [side * 10, 20] }],
  },
  plane: upright,
})
const scene = (sketches: DirectSketch[]): DirectDocument => ({ version: 1, sketches, bodies: [] }) as never

beforeAll(async () => {
  await warmGeometryKernel()
})

it('takes closed sketches as sections and everything open as guides', () => {
  const arc: DirectSketch = {
    id: 'arc',
    name: 'arc',
    closed: false,
    points: [],
    analytic: { kind: 'arc', center: [3, 4], radius: 5, start: 30, sweep: -200 },
    plane: upright,
  }
  const line: DirectSketch = {
    id: 'line',
    name: 'line',
    closed: false,
    points: [
      [1, 2],
      [3, 4],
    ],
  }
  const d = { ...scene([circle('low', 10, 0), arc, line, guide('g', 1)]) }
  const { sections, guides } = loftInputs(d, ['line', 'low', 'arc', 'g'])
  expect(sections).toEqual(['low'])
  expect(guides.map(g => g.length)).toEqual([1, 3, 1])
  expect(guides[0]![0]!.controlPoints).toEqual([
    [1, 2, 0],
    [3, 4, 0],
  ])
  for (const [i, curve] of guides[1]!.entries())
    for (const t of [0, 0.3, 1]) {
      const [x, y, z] = evaluateNurbsCurve(curve, t).point
      expect(Math.hypot(x! - 3, z! - 4)).toBeCloseTo(5, 12)
      expect(y).toBeCloseTo(0, 12)
      if (t === 0 && i === 0) expect(Math.atan2(z! - 4, x! - 3)).toBeCloseTo(Math.PI / 6, 12)
    }
})

it('makes a body that follows the guides between its sections', () => {
  const d = scene([circle('low', 10, 0), circle('high', 10, 20), guide('right', 1), guide('left', -1)])
  const options = { operation: 'loft', id: '', createdId: 'made', x: 0, y: 0, z: 0, axis: 'z', angle: 0, scale: 1 }
  const ids = ['low', 'right', 'high', 'left']
  const made = applySolidSceneEdit(d, { ...options, ids } as never).bodies.at(-1)!
  expect(made).toMatchObject({ id: 'made', name: 'Guided loft' })
  const brep = made.brep!
  expect(inspectNurbsBrep(brep)).toMatchObject({ topologyValid: true })
  expect(brep.bodies).toHaveLength(1)
  // Both guides are the outline of a body of revolution.
  let volume = 0
  const radius = (t: number) => 10 + 12 * t * (1 - t)
  const height = (t: number) => 18 * t * (1 - t) ** 2 + 42 * t ** 2 * (1 - t) + 20 * t ** 3
  for (let i = 0; i < 20000; i++)
    volume += Math.PI * radius((i + 0.5) / 20000) ** 2 * (height((i + 1) / 20000) - height(i / 20000))
  expect(analyzeNurbsBrep(brep).signedVolumeMm3).toBeCloseTo(volume, 1)
  const missed = structuredClone(d)
  missed.sketches[1]!.analytic!.center = [2, 0]
  expect(() => applySolidSceneEdit(missed, { ...options, ids } as never)).toThrow(/Guide \d misses section 2/)
  expect(() => applySolidSceneEdit(d, { ...options, ids: ['low', 'right'] } as never)).toThrow(/2–64/)
})

it('follows guides in Rush text', async () => {
  const round = (name: string, r: number) => {
    const w = Math.SQRT1_2
    const points = [
      [r, 0],
      [r, r],
      [0, r],
      [-r, r],
      [-r, 0],
      [-r, -r],
      [0, -r],
      [r, -r],
      [r, 0],
    ].map(([x, y]) => `[${x}mm,${y}mm]`)
    return `${name}=nurbs_curve(2,[0,0,0,0.25,0.25,0.5,0.5,0.75,0.75,1,1,1],[${points.join(',')}],[1,${w},1,${w},1,${w},1,${w},1])`
  }
  const text = [
    '// @rush/1',
    round('low', 10),
    round('high', 10),
    'side=nurbs_curve(3,[0,0,0,0,1,1,1,1],[[10mm,0mm,0mm],[14mm,0mm,6mm],[14mm,0mm,14mm],[10mm,0mm,20mm]],[1,1,1,1])',
    'body=brep_profile_loft(sections:[[[low]],[[high]]],heights:[0mm,20mm],guides:[[side]])',
    'show body.brep_tessellate(16)',
  ].join('\n')
  const node = compileRushFrontend(text).document.nodes.find(n => n.op === 'brep_profile_loft')!
  expect(node).toMatchObject({ guides: [[expect.any(String)]] })
  const result = await parseOpenSCAD(text)
  expect(result.meshes).toHaveLength(1)
  // One guide moves the sections as they are, so the volume stays that of a cylinder.
  expect(Math.abs(result.volume / (2000 * Math.PI) - 1)).toBeLessThan(0.01)
})

it('keeps lofts without guides as they were', () => {
  const line = (a: number[], b: number[]) => ({
    degree: 1,
    knots: [0, 0, 1, 1],
    controlPoints: [a, b],
    weights: [1, 1],
    periodic: false,
  })
  const square = [
    [0, 0],
    [4, 0],
    [4, 4],
    [0, 4],
  ]
  const loop = square.map((p, i) => line(p, square[(i + 1) % 4]!))
  expect(analyzeNurbsBrep(createProfileBrepLoft([[loop], [loop]], [0, 5])).signedVolumeMm3).toBeCloseTo(80, 9)
})
