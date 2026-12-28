import { beforeAll, expect, it } from 'vitest'
import type { DirectDocument } from '../src/app/directModeling'
import {
  analyzeNurbsBrep,
  booleanNurbsBrep,
  createBrepBox,
  inspectNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import * as geometryKernel from '../src/kernel/geometry/kernel'
import type { NurbsCurve } from '../src/kernel/nurbsCurve'
import { bezierNurbsCurve, circleNurbsArc, circleNurbsCurve } from '../src/kernel/nurbsConstructors'
import { applySolidSweepBody } from '../src/kernel/solidSweepBody'

beforeAll(async () => {
  await geometryKernel.warmGeometryKernel()
})

const paths: [string, NurbsCurve, NurbsCurve][] = [
  ['an arc', circleNurbsCurve([20, 0, 0], [0, 1, 0], 2), circleNurbsArc([0, 0, 0], [0, 0, 1], 20, 0, 90)],
  [
    'a spline',
    circleNurbsCurve([0, 0, 0], [1, 0, 0], 2),
    bezierNurbsCurve([
      [0, 0, 0],
      [12, 0, 0],
      [18, 12, 4],
      [30, 14, 6],
    ]),
  ],
]
const doc = (profile: NurbsCurve, path: NurbsCurve, bodies: DirectDocument['bodies'] = []): DirectDocument =>
  ({
    version: 1,
    sketches: [],
    bodies,
    curves: [
      { id: 'prof', name: 'Profile', curve: profile },
      { id: 'path', name: 'Path', curve: path },
    ],
  }) as DirectDocument
const options = { profileId: 'prof', pathId: 'path', name: 'Tube' }
const volume = (model: NurbsBrep) => {
  expect(inspectNurbsBrep(model)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  return analyzeNurbsBrep(model, 1e-6).signedVolumeMm3
}

it.each(paths)(
  'C9: a body swept along %s is cut, joined and used as a tool',
  (_, profile, path) => {
    const made = applySolidSweepBody(doc(profile, path), { ...options, id: 'tube', operation: 'new', targetId: '' })
    const tube = made.bodies[0]!.brep!
    const [x, y, z] = [0, 1, 2].map(
      i => tube.vertices.map(v => v.point[i]!).sort((a, b) => a - b)[tube.vertices.length >> 1]!,
    )
    const block = createBrepBox([x! - 5, y! - 4, z! - 6], [x! + 4, y! + 5, z! + 1])
    const [first, second] = [volume(tube), volume(block)]
    const common = volume(booleanNurbsBrep(tube, block, 'intersection'))
    expect(common).toBeGreaterThan(1)
    expect(Math.abs(volume(booleanNurbsBrep(tube, block, 'difference')) + common - first)).toBeLessThan(1e-2)
    expect(Math.abs(volume(booleanNurbsBrep(tube, block, 'union')) + common - first - second)).toBeLessThan(1e-2)
    // The same cut from the sweep panel, with the block as the target.
    const target = { id: 'block', name: 'Block', brep: block, mesh: made.bodies[0]!.mesh }
    const cut = applySolidSweepBody(doc(profile, path, [target]), {
      ...options,
      id: 'x',
      operation: 'difference',
      targetId: 'block',
    })
    expect(Math.abs(volume(cut.bodies[0]!.brep!) + common - second)).toBeLessThan(1e-2)
  },
  240_000,
)
