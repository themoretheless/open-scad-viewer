import { expect, it } from 'vitest'
import { solidBodyEdges } from '../src/kernel/solidBodyEdges'
import { solidExactEdgeFeature } from '../src/kernel/solidExactEdgeFeature'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { solidTopology } from '../src/app/directSolidTools'
it('keeps exact edge identities and samples independent of display tessellation', () => {
  const brep = createBrepBox([0, 0, 0], [10, 8, 6])
  const body = { id: 'b', name: 'B', brep, mesh: tessellateNurbsBrep(brep) }
  const original = solidBodyEdges(body)
  expect(original).toHaveLength(12)
  expect(original.map(edge => edge.id)).toEqual(brep.topologyIds!.edges)
  const rounded = solidExactEdgeFeature(body, [0], 0.5, 'fillet', 'brep').body
  const edges = solidBodyEdges(rounded)
  expect(edges).toHaveLength(rounded.brep.edges.length)
  expect(edges.length).toBeLessThan(solidTopology(rounded.mesh).edges.length)
  expect(edges.some(edge => edge.points.length > 2)).toBe(true)
  expect(solidBodyEdges({ ...rounded, mesh: tessellateNurbsBrep(rounded.brep, 3) })).toEqual(edges)
  for (const edge of edges) {
    expect(edge.points[0]).toEqual(rounded.brep.edges[edge.index].curve.controlPoints[0])
  }
})
it('keeps polygon feature edges for mesh-only bodies', () => {
  const brep = createBrepBox([0, 0, 0], [10, 8, 6]),
    mesh = tessellateNurbsBrep(brep)
  expect(solidBodyEdges({ id: 'm', name: 'Mesh', mesh })).toHaveLength(solidTopology(mesh).edges.length)
})
it('samples only the shared active edge interval and retains the edge identity', () => {
  const brep = createBrepBox([0, 0, 0], [10, 8, 6])
  const body = { id: 'b', name: 'B', brep, mesh: tessellateNurbsBrep(brep) }
  const [a, b] = brep.edges[0].curve.controlPoints
  const controls = (t: number) => a.map((value, axis) => value + t * (b[axis] - value))
  brep.edges[0].curve.controlPoints = [controls(-0.5), controls(1.5)]
  const uses = brep.loops.flatMap(wire => wire.coedges.filter(c => c.edge === 0))
  for (const use of uses) {
    use.definesEdgeInterval = true
    use.trim = { curveParameter: [0.25, 0.75], pcurveParameter: [1, 0], periodicLift: [[0, 0], [0, 0]] }
  }
  expect(solidBodyEdges(body)[0]).toMatchObject({ id: brep.topologyIds!.edges[0], points: [a, b] })
  uses[1].trim!.curveParameter = [0.25, 0.8]
  expect(() => solidBodyEdges(body)).toThrow('Incident coedges disagree')
})
