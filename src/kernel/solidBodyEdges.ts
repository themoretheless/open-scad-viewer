import type { DirectBody } from '../app/directModeling'
import { solidTopology } from '../app/directSolidTools'
import { sampleSolidNurbsCurve } from './solidNurbs'
import { evaluateNurbsCurvePoints, type NurbsCurve } from './nurbsCurve'
import type { NurbsBrep } from './geometry/brep'

function activeEdgeIntervals(brep: NurbsBrep) {
  if (!brep.loops.some(wire => wire.coedges.some(coedge => coedge.definesEdgeInterval))) return undefined
  const intervals = new Map<number, [number, number] | null>()
  for (const wire of brep.loops) {
    for (const coedge of wire.coedges) {
      const interval = coedge.definesEdgeInterval ? coedge.trim?.curveParameter : null
      if (interval === undefined || (interval && (!interval.every(Number.isFinite) || interval[0] >= interval[1])))
        throw Error('Invalid active edge interval.')
      if (intervals.has(coedge.edge)) {
        const previous = intervals.get(coedge.edge)
        if (previous?.[0] !== interval?.[0] || previous?.[1] !== interval?.[1])
          throw Error('Incident coedges disagree on the active edge interval.')
      }
      intervals.set(coedge.edge, interval)
    }
  }
  return intervals
}

function edgePoints(curve: NurbsCurve, interval: [number, number] | null | undefined): number[][] {
  if (!interval) {
    return curve.degree === 1 ? curve.controlPoints.map(point => [...point]) : sampleSolidNurbsCurve(curve, 24)
  }
  const [start, end] = interval
  const lo = curve.knots[curve.degree]
  const hi = curve.knots[curve.controlPoints.length]
  if (lo === undefined || hi === undefined || start < lo || end > hi)
    throw Error('Active edge interval exceeds the carrier domain.')
  const parameters = curve.degree === 1
    ? [start, ...new Set(curve.knots.filter(u => start < u && u < end)), end]
    : [start, ...Array.from({ length: 23 }, (_, i) => start + ((i + 1) / 24) * (end - start)), end]
  return evaluateNurbsCurvePoints(curve, parameters)
}

/** Exact bodies expose their authored topology, never tessellation diagonals. */
export function solidBodyEdges(body: DirectBody) {
  if (body.brep) {
    return solidBrepEdgePaths(body.brep, body.id)
  }
  return solidTopology(body.mesh).edges.map((edge, index) => ({
    index,
    id: `${body.id}:mesh-edge:${index}`,
    a: edge.a,
    b: edge.b,
    points: [edge.a, edge.b].map(vertex => Array.from(body.mesh.positions.slice(vertex * 3, vertex * 3 + 3))),
  }))
}


export function solidBrepEdgePaths(brep: NurbsBrep, bodyId: string, indexes?: readonly number[]) {
  const intervals = activeEdgeIntervals(brep)
  const path = (edge: NurbsBrep['edges'][number] | undefined, index: number) => {
    if (!edge) throw Error('Missing B-rep edge for display.')
    return {
      index,
      id: brep.topologyIds?.edges[index] ?? `${bodyId}:edge:${index}`,
      a: edge.vertices[0],
      b: edge.vertices[1],
      points: edgePoints(edge.curve, intervals?.get(index)),
    }
  }
  return indexes ? indexes.map(index => path(brep.edges[index], index)) : brep.edges.map(path)
}
