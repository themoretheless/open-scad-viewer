import type { DirectBody, DirectDocument } from '../app/directModeling'
import { callGeometryRust } from './geometry/kernel'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep'
import { resolveSolidInstances } from './solidInstances'

const MAX_SHARED_BODIES = 64
const CONGRUENCE_TOLERANCE = 1e-6

type Point = number[]

interface SharedReport {
  definitionIdentities: readonly string[]
  occurrenceIdentities: readonly string[]
}

interface SharedCurve {
  degree: number
  knots: number[]
  controlPoints: number[][]
  weights: number[]
  periodic?: boolean
}

interface SharedSurface {
  degreeU: number
  degreeV: number
  knotsU: number[]
  knotsV: number[]
  controlPoints: number[][][]
  weights: number[][]
  periodicU?: boolean
  periodicV?: boolean
}

interface SharedBrep {
  vertices: { point: Point }[]
  edges: { vertices: [number, number]; curve: SharedCurve; degenerate?: boolean }[]
  loops: { coedges: { edge: number; reversed: boolean; pcurve: SharedCurve }[] }[]
  faces: { surface: SharedSurface; outer: number; holes: number[] }[]
  shells: { faces: { face: number; reversed: boolean }[]; closed: boolean }[]
  bodies: { outerShell: number; innerShells: number[] }[]
}

const near = (a: number, b: number) => Math.abs(a - b) <= CONGRUENCE_TOLERANCE
const nearArray = (a: readonly number[], b: readonly number[]) =>
  a.length === b.length && a.every((value, index) => near(value, b[index]!))

function sameCurve(a: SharedCurve, b: SharedCurve, translation: Point, dimensional = 3): boolean {
  if (
    a.degree !== b.degree ||
    Boolean(a.periodic) !== Boolean(b.periodic) ||
    !nearArray(a.knots, b.knots) ||
    !nearArray(a.weights, b.weights) ||
    a.controlPoints.length !== b.controlPoints.length
  )
    return false
  return a.controlPoints.every((point, index) => {
    const other = b.controlPoints[index]!
    if (point.length !== other.length) return false
    return point.every((value, axis) => {
      const shift = axis < dimensional && axis < translation.length ? translation[axis]! : 0
      return near(value + shift, other[axis]!)
    })
  })
}

function sameSurface(a: SharedSurface, b: SharedSurface, translation: Point): boolean {
  if (
    a.degreeU !== b.degreeU ||
    a.degreeV !== b.degreeV ||
    Boolean(a.periodicU) !== Boolean(b.periodicU) ||
    Boolean(a.periodicV) !== Boolean(b.periodicV) ||
    !nearArray(a.knotsU, b.knotsU) ||
    !nearArray(a.knotsV, b.knotsV) ||
    a.controlPoints.length !== b.controlPoints.length ||
    a.weights.length !== b.weights.length
  )
    return false
  return a.controlPoints.every((row, u) => {
    const otherRow = b.controlPoints[u]!
    return (
      row.length === otherRow.length &&
      row.every((point, v) => {
        const other = otherRow[v]!
        return (
          point.length === other.length &&
          point.every((value, axis) => near(value + translation[axis]!, other[axis]!)) &&
          near(a.weights[u]![v]!, b.weights[u]![v]!)
        )
      })
    )
  })
}

/** The geometry-only STEP route flattens assembly occurrences. Two occurrences
 * of one definition differ only by a placement; compare the complete indexed
 * geometry after applying the placement translation. */
function sameTranslatedBody(a: SharedBrep, b: SharedBrep, translation: Point): boolean {
  if (
    a.vertices.length !== b.vertices.length ||
    a.edges.length !== b.edges.length ||
    a.loops.length !== b.loops.length ||
    a.faces.length !== b.faces.length ||
    a.shells.length !== b.shells.length ||
    a.bodies.length !== b.bodies.length
  )
    return false
  if (
    !a.vertices.every((vertex, index) =>
      vertex.point.every((value, axis) => near(value + translation[axis]!, b.vertices[index]!.point[axis]!)),
    )
  )
    return false
  if (
    !a.edges.every((edge, index) => {
      const other = b.edges[index]!
      return (
        Boolean(edge.degenerate) === Boolean(other.degenerate) &&
        nearArray(edge.vertices, other.vertices) &&
        sameCurve(edge.curve, other.curve, translation)
      )
    })
  )
    return false
  if (
    !a.faces.every((face, index) => {
      const other = b.faces[index]!
      return (
        nearArray([face.outer], [other.outer]) &&
        nearArray(face.holes, other.holes) &&
        sameSurface(face.surface, other.surface, translation)
      )
    })
  )
    return false
  if (
    !a.loops.every((loop, index) => {
      const other = b.loops[index]!
      return (
        loop.coedges.length === other.coedges.length &&
        loop.coedges.every((coedge, coedgeIndex) => {
          const otherCoedge = other.coedges[coedgeIndex]!
          return (
            coedge.edge === otherCoedge.edge &&
            coedge.reversed === otherCoedge.reversed &&
            sameCurve(coedge.pcurve, otherCoedge.pcurve, [0, 0, 0], 2)
          )
        })
      )
    })
  )
    return false
  if (
    !a.shells.every((shell, index) => {
      const other = b.shells[index]!
      return (
        shell.closed === other.closed &&
        shell.faces.length === other.faces.length &&
        shell.faces.every(
          (face, faceIndex) =>
            face.face === other.faces[faceIndex]!.face && face.reversed === other.faces[faceIndex]!.reversed,
        )
      )
    })
  )
    return false
  return a.bodies.every((body, index) => {
    const other = b.bodies[index]!
    return body.outerShell === other.outerShell && nearArray(body.innerShells, other.innerShells)
  })
}

function originOf(body: SharedBrep): Point | undefined {
  if (body.vertices.length) return body.vertices[0]!.point.map(value => value)
  const first = body.faces[0]?.surface.controlPoints[0]?.[0]
  return first?.map(value => value)
}

function translationBetween(a: SharedBrep, b: SharedBrep): Point | undefined {
  const from = originOf(a)
  const to = originOf(b)
  if (!from || !to || from.length !== to.length) return undefined
  return to.map((value, axis) => value - from[axis]!)
}

function translationMatrix(translation: Point): number[][] {
  return [
    [1, 0, 0, translation[0] ?? 0],
    [0, 1, 0, translation[1] ?? 0],
    [0, 0, 1, translation[2] ?? 0],
    [0, 0, 0, 1],
  ]
}

function directBodyGeometry(model: NurbsBrep): Pick<DirectBody, 'mesh' | 'brep'> {
  return { brep: model, mesh: tessellateNurbsBrep(model, 8) }
}

/**
 * Preserve a shared STEP part definition when the geometry-only route has
 * flattened several translated occurrences into one model. Returns undefined
 * when the bodies do not form a provable shared-definition set, so callers
 * keep the established flattened import unchanged.
 */
export function splitSharedStepBodies(model: NurbsBrep, report: SharedReport, name: string): DirectBody[] | undefined {
  const occurrences = report.occurrenceIdentities.length
  const definitions = report.definitionIdentities.length
  if (occurrences <= definitions || definitions < 1 || model.bodies.length !== occurrences) return undefined
  if (model.bodies.length < 2 || model.bodies.length > MAX_SHARED_BODIES) return undefined
  let extracted: NurbsBrep[]
  try {
    extracted = model.bodies.map(
      (_, bodyIndex) => callGeometryRust<{ model: NurbsBrep }>('brep_extract_body', { model, bodyIndex }).model,
    )
  } catch {
    return undefined
  }
  const clusters: Array<{ definition: number; occurrences: number[] }> = []
  for (let index = 0; index < extracted.length; index++) {
    const body = extracted[index]! as unknown as SharedBrep
    const match = clusters.find(cluster => {
      const definitionBody = extracted[cluster.definition]! as unknown as SharedBrep
      const translation = translationBetween(definitionBody, body)
      return translation !== undefined && sameTranslatedBody(definitionBody, body, translation)
    })
    if (match) match.occurrences.push(index)
    else clusters.push({ definition: index, occurrences: [index] })
  }
  if (clusters.length !== definitions || !clusters.some(cluster => cluster.occurrences.length > 1)) return undefined
  const bodies: DirectBody[] = []
  for (const [clusterIndex, cluster] of clusters.entries()) {
    const definitionBody = extracted[cluster.definition]!
    const sourceId = crypto.randomUUID()
    const sourceName = clusters.length === 1 ? name : `${name} · part ${clusterIndex + 1}`
    const sourceGeometry = directBodyGeometry(definitionBody)
    bodies.push({ id: sourceId, name: sourceName, ...sourceGeometry })
    const definitionOrigin = originOf(definitionBody as unknown as SharedBrep) ?? [0, 0, 0]
    for (const [instanceIndex, occurrence] of cluster.occurrences.slice(1).entries()) {
      const body = extracted[occurrence]!
      const bodyOrigin = originOf(body as unknown as SharedBrep) ?? [0, 0, 0]
      const translation = bodyOrigin.map((value, axis) => value - (definitionOrigin[axis] ?? 0))
      const instanceGeometry = directBodyGeometry(body)
      bodies.push({
        ...instanceGeometry,
        id: crypto.randomUUID(),
        name: `${sourceName} · ${instanceIndex + 2}`,
        instance: { sourceId, matrix: translationMatrix(translation) },
      })
    }
  }
  // The instance bodies carry their own validated geometry above; resolve the
  // placed copies from the shared definition so a later source edit updates all
  // occurrences through the normal instance path.
  const provisional: DirectDocument = { version: 1, sketches: [], bodies }
  return resolveSolidInstances(provisional).bodies
}
