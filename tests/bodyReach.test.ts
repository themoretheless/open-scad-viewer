import { describe, expect, it } from 'vitest'
import { bodyReach } from '../src/app/bodyReach'
import { extrudeHeightUpToBody } from '../src/app/directExtrusion'
import {
  booleanNurbsBrep,
  createBrepBox,
  createBrepCylinder,
  createBrepSphere,
  createBrepTorus,
  tessellateNurbsBrep,
  transformNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'

const tilted = (angle: number, [x, y, z] = [0, 0, 0]) => [
  [1, 0, 0, x!],
  [0, Math.cos(angle), -Math.sin(angle), y!],
  [0, Math.sin(angle), Math.cos(angle), z!],
  [0, 0, 0, 1],
]
const body = (brep: NurbsBrep) => ({ id: 'b', brep, mesh: tessellateNurbsBrep(brep, 8) })
const up = [0, 0, 1]

describe('exact reach of a body along a direction', () => {
  it('finds the top of a tilted ball and of a tilted ring inside their faces', () => {
    const ball = body(transformNurbsBrep(createBrepSphere(5), tilted(0.3, [1, 2, 9])))
    const ring = body(transformNurbsBrep(createBrepTorus(6, 2), tilted(0.7)))
    const top = 6 * Math.sin(0.7) + 2
    // The meshes stop short of both.
    expect(Math.max(...ring.mesh.positions)).toBeLessThan(6 + 2 + 1e-9)
    expect(bodyReach(ball.brep, ball.mesh.positions, up)).toBeCloseTo(14, 7)
    expect(bodyReach(ring.brep, ring.mesh.positions, up)).toBeCloseTo(top, 7)
  })
  it('finds the top on the rim of a tilted cylinder and on a slanted direction', () => {
    const angle = 0.4,
      bar = body(transformNurbsBrep(createBrepCylinder(4, 20), tilted(angle)))
    const top = 20 * Math.cos(angle) + 4 * Math.sin(angle)
    expect(bodyReach(bar.brep, bar.mesh.positions, up)).toBeCloseTo(top, 7)
    const ball = body(createBrepSphere(5))
    expect(bodyReach(ball.brep, ball.mesh.positions, [0.48, 0.6, 0.64])).toBeCloseTo(5, 7)
  })
  it('does not take a level point that the trims cut away', () => {
    const cut = body(
      booleanNurbsBrep(
        transformNurbsBrep(createBrepSphere(5), tilted(0.3)),
        createBrepBox([-9, -1, 3], [9, 9, 9]),
        'difference',
      ),
    )
    // Of the cap only the side y < -1 is left.
    expect(bodyReach(cut.brep, cut.mesh.positions, up)).toBeCloseTo(Math.sqrt(24), 7)
  })
  it('gives extrusions the height of the surface on both sides and with an offset', () => {
    const ball = body(transformNurbsBrep(createBrepSphere(5), tilted(0.3, [1, 2, 9])))
    expect(extrudeHeightUpToBody(undefined, 0, ball, 'near')).toBeCloseTo(4, 7)
    expect(extrudeHeightUpToBody(undefined, 1.5, ball, 'far')).toBeCloseTo(12.5, 7)
    const over = { origin: [0, 0, 30], u: [1, 0, 0], v: [0, 1, 0] }
    expect(extrudeHeightUpToBody(over, 0, ball, 'near')).toBeCloseTo(-16, 7)
    expect(extrudeHeightUpToBody(over, 0, ball, 'far')).toBeCloseTo(-26, 7)
  })
})
