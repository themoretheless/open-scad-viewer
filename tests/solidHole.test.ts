import { beforeAll, describe, expect, it } from 'vitest'
import { emptyDirectDocument, type DirectBody, type DirectDocument, type Point2 } from '../src/app/directModeling'
import { solidTopology } from '../src/app/directSolidTools'
import { presentKernelError } from '../src/i18n/kernelErrors'
import {
  createBrepBox,
  createBrepCylinder,
  tessellateNurbsBrep,
  transformNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import { holeAxes, mouthFitsFace } from '../src/kernel/solidHole'
import type { SolidHoleOptions } from '../src/kernel/solidHoleOptions'

beforeAll(() => warmGeometryKernel())

const TILT = 0.4
const TILTED = [
  [Math.cos(TILT), 0, Math.sin(TILT), 3],
  [0, 1, 0, 5],
  [-Math.sin(TILT), 0, Math.cos(TILT), 7],
  [0, 0, 0, 1],
]
const box = () => createBrepBox([-20, -15, -20], [20, 15, 0])

function bodyOf(brep: NurbsBrep): DirectBody {
  const { positions, indices } = tessellateNurbsBrep(brep, 12)
  return { id: 'b', name: 'b', brep, mesh: { positions, indices } }
}
/** The display face whose outward normal is closest to the direction. */
function faceAlong(body: DirectBody, direction: readonly number[]) {
  const score = solidTopology(body.mesh).faces.map(f => f.normal.reduce((s, x, i) => s + x * direction[i]!, 0))
  return score.indexOf(Math.max(...score))
}
function meshVolume(brep: NurbsBrep) {
  const { positions: p, indices } = tessellateNurbsBrep(brep, 32)
  let volume = 0
  for (let i = 0; i < indices.length; i += 3) {
    const [a, b, c] = [indices[i]! * 3, indices[i + 1]! * 3, indices[i + 2]! * 3]
    volume +=
      p[a]! * (p[b + 1]! * p[c + 2]! - p[b + 2]! * p[c + 1]!) -
      p[a + 1]! * (p[b]! * p[c + 2]! - p[b + 2]! * p[c]!) +
      p[a + 2]! * (p[b]! * p[c + 1]! - p[b + 1]! * p[c]!)
  }
  return volume / 6
}
async function drill(body: DirectBody, face: number, hole: Partial<SolidHoleOptions>) {
  const answers: { ok: boolean; result?: DirectDocument; error?: { code?: string; field?: string } }[] = []
  const handle = createMainSolidWorkerHandler(message => answers.push(message as never))
  const document = { ...emptyDirectDocument(), bodies: [body] }
  const options = { operation: 'hole', id: 'b', face, edges: [], openings: [], segments: 12, ...hole }
  await handle({ version: 1, id: 1, job: { kind: 'bodyEdit', document, options } })
  expect(answers).toHaveLength(1)
  return answers[0]!
}

const plain = { holeDiameter: 8 }
const stepped = { holeKind: 'counterbore', holeDiameter: 8, holeHeadDiameter: 14, holeHeadDepth: 5 } as const
// A 90 degree cone from radius 7 to 4 is 3 mm deep; the point of a drill of radius 4 at 90 degrees is 4 mm high.
const sunk = { holeKind: 'countersink', holeDiameter: 8, holeHeadDiameter: 14 } as const
const SINK = (3 * (49 + 28 + 16)) / 3
describe.each([
  ['through countersunk', { ...sunk, holeThrough: true }, SINK + 16 * 17],
  ['blind countersunk', { ...sunk, holeThrough: false, holeDepth: 12 }, SINK + 16 * 9],
  ['pointed', { ...plain, holeThrough: false, holeDepth: 12, holePointAngle: 90 }, 16 * 12 + (16 * 4) / 3],
  [
    'pointed counterbored',
    { ...stepped, holeThrough: false, holeDepth: 12, holePointAngle: 90 },
    49 * 5 + 16 * 7 + (16 * 4) / 3,
  ],
  ['blind', { ...plain, holeThrough: false, holeDepth: 12 }, 16 * 12],
  ['through', { ...plain, holeThrough: true }, 16 * 20],
  ['blind counterbored', { ...stepped, holeThrough: false, holeDepth: 12 }, 49 * 5 + 16 * 7],
  ['through counterbored', { ...stepped, holeThrough: true }, 49 * 5 + 16 * 15],
] as [string, Partial<SolidHoleOptions>, number][])('%s hole', (_name, hole, removedOverPi) => {
  it.each([
    ['a block', box(), [0, 0, 1]],
    ['a tilted block', transformNurbsBrep(box(), TILTED), [Math.sin(TILT), 0, Math.cos(TILT)]],
    [
      'a cylinder',
      transformNurbsBrep(createBrepCylinder(15, 20), [
        [1, 0, 0, 0],
        [0, 1, 0, 0],
        [0, 0, 1, -20],
        [0, 0, 0, 1],
      ]),
      [0, 0, 1],
    ],
  ])('removes its volume from %s', async (_stock, brep, up) => {
    const body = bodyOf(brep)
    const answer = await drill(body, faceAlong(body, up), hole)
    expect(answer.error).toBeUndefined()
    const result = answer.result!.bodies[0]!
    expect(result).toMatchObject({ id: 'b', name: 'b' })
    const removed = meshVolume(brep) - meshVolume(result.brep!)
    expect(Math.abs(removed / (Math.PI * removedOverPi) - 1)).toBeLessThan(2e-3)
  })
})

it('places the axis from the middle of the face and drills again beside the first hole', async () => {
  const start = bodyOf(box())
  const hole = { holeDiameter: 6, holeThrough: true }
  const first = (await drill(start, faceAlong(start, [0, 0, 1]), { ...hole, holeX: 8 })).result!.bodies[0]!
  const second = (await drill(first, faceAlong(first, [0, 0, 1]), { ...hole, holeX: -8 })).result!.bodies[0]!
  const walls = (brep: NurbsBrep) => new Set(brep.vertices.map(v => Math.round(v.point[0]!)))
  expect([...walls(second.brep!)].filter(x => Math.abs(x) < 20).every(x => Math.abs(Math.abs(x) - 8) <= 3)).toBe(true)
  const removed = meshVolume(start.brep!) - meshVolume(second.brep!)
  expect(Math.abs(removed / (2 * Math.PI * 9 * 20) - 1)).toBeLessThan(2e-3)
  const again = await drill(second, faceAlong(second, [0, 0, 1]), { ...hole, holeX: -8 })
  expect(again.error).toMatchObject({ code: 'DIRECT_HOLE_POSITION' })
})

it('drills beside a countersunk hole', async () => {
  const start = bodyOf(box())
  const hole = { ...sunk, holeThrough: true, holeHeadDiameter: 10 }
  const first = (await drill(start, faceAlong(start, [0, 0, 1]), { ...hole, holeX: 8 })).result!.bodies[0]!
  const second = (await drill(first, faceAlong(first, [0, 0, 1]), { ...hole, holeX: -8 })).result!.bodies[0]!
  const removed = meshVolume(start.brep!) - meshVolume(second.brep!)
  expect(Math.abs(removed / (2 * Math.PI * ((25 + 20 + 16) / 3 + 16 * 19)) - 1)).toBeLessThan(2e-3)
})

it.each([
  [{ ...sunk, holeHeadAngle: 5 }, 'DIRECT_HOLE_ANGLE', 'holeHeadAngle'],
  [{ holeThrough: false, holePointAngle: 0 }, 'DIRECT_HOLE_ANGLE', 'holePointAngle'],
  [{ ...sunk, holeHeadDiameter: 60 }, 'DIRECT_HOLE_POSITION', 'holeX'],
  [{ ...sunk, holeThrough: false, holeDepth: 3 }, 'DIRECT_HOLE_HEAD', 'holeHeadDiameter'],
  [{ holeDiameter: 0 }, 'DIRECT_HOLE_SIZE', 'holeDiameter'],
  [{ holeThrough: false, holeDepth: -1 }, 'DIRECT_HOLE_SIZE', 'holeDepth'],
  [{ ...stepped, holeHeadDiameter: 8 }, 'DIRECT_HOLE_HEAD', 'holeHeadDiameter'],
  [{ ...stepped, holeThrough: false, holeDepth: 5 }, 'DIRECT_HOLE_HEAD', 'holeHeadDepth'],
  [{ ...stepped, holeThrough: true, holeHeadDepth: 20 }, 'DIRECT_HOLE_HEAD', 'holeHeadDepth'],
  [{ holeDiameter: 8, holeX: 17 }, 'DIRECT_HOLE_POSITION', 'holeX'],
  [{ holeDiameter: 60 }, 'DIRECT_HOLE_POSITION', 'holeX'],
] as [Partial<SolidHoleOptions>, string, string][])('refuses %o', async (hole, code, field) => {
  const body = bodyOf(box())
  const { error } = await drill(body, faceAlong(body, [0, 0, 1]), hole)
  expect(error).toMatchObject({ code, field })
  expect(presentKernelError(error, 'ru').message).not.toContain('DIRECT_')
})

it('refuses a curved face and a body without a B-rep', async () => {
  const cylinder = bodyOf(createBrepCylinder(15, 20))
  expect((await drill(cylinder, faceAlong(cylinder, [1, 0, 0]), plain)).error).toBeDefined()
  const { brep: _brep, ...mesh } = bodyOf(box())
  expect((await drill(mesh, 0, plain)).error).toMatchObject({ code: 'DIRECT_HOLE_BODY' })
})

it('accepts a mouth only when all of it lies on the face', () => {
  const square: Point2[] = [
    [0, 0],
    [10, 0],
    [10, 10],
    [0, 10],
  ]
  const inner: Point2[] = [
    [4, 4],
    [6, 4],
    [6, 6],
    [4, 6],
  ]
  expect(mouthFitsFace([square], [5, 5], 4.9)).toBe(true)
  expect(mouthFitsFace([square], [5, 5], 5.1)).toBe(false)
  expect(mouthFitsFace([square], [20, 5], 1)).toBe(false)
  expect(mouthFitsFace([square, inner], [5, 5], 0.5)).toBe(false)
  expect(mouthFitsFace([square, inner], [2, 5], 1.5)).toBe(true)
})

it('keeps the offset axes fixed by the direction of the face', () => {
  const near = (axes: readonly number[][]) => axes.map(axis => axis.map(x => Math.round(x * 1e9) / 1e9 + 0))
  expect(near(holeAxes([0, 0, 1]))).toEqual([
    [1, 0, 0],
    [0, 1, 0],
  ])
  expect(near(holeAxes([0, 0, -1]))).toEqual([
    [1, 0, 0],
    [0, -1, 0],
  ])
  expect(near(holeAxes([0, -1, 0]))).toEqual([
    [1, 0, 0],
    [0, 0, 1],
  ])
  expect(near(holeAxes([1, 0, 0]))).toEqual([
    [0, 1, 0],
    [0, 0, 1],
  ])
})
