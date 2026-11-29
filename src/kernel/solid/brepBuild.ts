/**
 * Executes a recorded exact graph and turns each root into a Solid workspace body.
 *
 * A `DirectBody` carries both representations: the exact `brep` the Solid tools operate
 * on, and the `mesh` that is drawn. The NURBS kernel produces both from one build, the
 * body's own validation then checks that they agree, so nothing here invents geometry.
 *
 * A root that the recorder marked inexact is refused by name rather than approximated.
 */
import { buildOwnNurbs } from '../../language/rushGraphNurbsKernel'
import { brepGearFaceCount, gearDisplaySegments, type NurbsBrep } from '../geometry/brep'
import { normalizePolygonMesh } from '../geometry/polygon'
import type { DirectBody } from '../../app/directModeling'
import { invertMatrixF64 } from '../geometry/matrixInverse'
import type { BrepNode } from './brepGraph'

/** Display tessellation only; the stored body keeps its exact topology. */
const DISPLAY_SEGMENTS = 12

/** The NURBS document contract caps a graph at 128 nodes. */
const MAX_NODES = 128

export type ExactSolidRoot = { name: string; id: string } | { name: string; inexact: string }

export class InexactSolidError extends Error {
  constructor(
    readonly bodyName: string,
    readonly operation: string,
  ) {
    super(`"${bodyName}" uses ${operation}, which has no exact solid form. Open this model in Mesh instead.`)
    this.name = 'InexactSolidError'
  }
}

/**
 * Builds one body per root. Roots are built separately so the Solid workspace keeps
 * them as distinct bodies, which is also what the source expressed.
 */
export function buildExactSolidBodies(nodes: readonly BrepNode[], roots: readonly ExactSolidRoot[]): DirectBody[] {
  const bodies: DirectBody[] = []
  const prototypes = new Map<string, { sourceId: string; inverse: number[][] }>()
  const byId = new Map(nodes.map(node => [node.id, node]))

  for (const root of roots) {
    if ('inexact' in root) throw new InexactSolidError(root.name, root.inexact)
    const body = buildExactSolidBody(nodes, root.id, root.name)
    bodies.push(body)
    let node = byId.get(root.id)
    let placement = [
      [1, 0, 0, 0],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ]
    while (node?.op === 'transform') {
      placement = compose(placement, node.matrix as number[][])
      node = byId.get(String(node.input))
    }
    if (node?.op !== 'brep_gear') continue
    // Only rigid placements preserve the tooth dimensions of the source body.
    const rigid = [0, 1, 2].every(i =>
      [0, 1, 2].every(
        j => Math.abs(placement.slice(0, 3).reduce((sum, row) => sum + row[i]! * row[j]!, 0) - Number(i === j)) < 1e-12,
      ),
    )
    if (!rigid) continue
    const prototype = prototypes.get(node.id)
    if (prototype) {
      body.instance = { sourceId: prototype.sourceId, matrix: compose(placement, prototype.inverse) }
    } else {
      const inverse = invertMatrixF64(placement.flat())
      if (inverse)
        prototypes.set(node.id, {
          sourceId: body.id,
          inverse: placement.map((_, i) => Array.from(inverse.slice(i * 4, i * 4 + 4))),
        })
    }
  }
  return bodies
}

function compose(left: number[][], right: number[][]): number[][] {
  return left.map(row => right[0]!.map((_, j) => row.reduce((sum, value, k) => sum + value * right[k]![j]!, 0)))
}

function buildExactSolidBody(nodes: readonly BrepNode[], root: string, name: string): DirectBody {
  const reachable = reachableFrom(nodes, root)
  if (reachable.length > MAX_NODES) {
    throw new Error(
      `"${name}" needs ${reachable.length} exact operations, more than the ${MAX_NODES} a NURBS document allows.`,
    )
  }
  const document = {
    language: 'rush/nurbs-1',
    units: 'mm',
    parameters: [],
    nodes: reachable,
    root,
  }
  const built = buildOwnNurbs(document, {
    action: 'build',
    display: { segments: displaySegments(reachable), subdivisionLevels: 1 },
  })
  const mesh = (built as { mesh?: { positions: ArrayLike<number>; indices: ArrayLike<number> } }).mesh
  if (!mesh) throw new Error(`"${name}" produced no displayable geometry.`)
  const definitions = built.report.definitions as Record<string, { kind: string } & Record<string, unknown>>
  const definition = definitions[root]
  if (definition?.kind !== 'brep') {
    throw new Error(`"${name}" did not resolve to an exact solid.`)
  }
  const { kind: _kind, ...brep } = definition
  return {
    id: crypto.randomUUID(),
    name,
    mesh: normalizePolygonMesh({ positions: mesh.positions, indices: mesh.indices }),
    brep: brep as unknown as NurbsBrep,
  }
}

/** Coarser display for bodies whose face count would overrun the triangle budget. */
function displaySegments(nodes: readonly BrepNode[]): number {
  let faces = 0
  for (const node of nodes) {
    if (node.op !== 'brep_gear') continue
    const gear = node as unknown as { teeth: number; herringbone?: boolean; bore?: number; internal?: boolean }
    faces += brepGearFaceCount(gear)
  }
  return gearDisplaySegments(faces, DISPLAY_SEGMENTS)
}

/**
 * The nodes one root actually needs. Roots are built independently, so sending the
 * whole recording every time would spend the node budget on unrelated bodies.
 */
function reachableFrom(nodes: readonly BrepNode[], root: string): BrepNode[] {
  const byId = new Map(nodes.map(node => [node.id, node]))
  const seen = new Set<string>()
  const order: BrepNode[] = []
  const visit = (id: string) => {
    if (seen.has(id)) return
    const node = byId.get(id)
    if (!node) throw new Error(`Exact graph references a missing node ${id}.`)
    seen.add(id)
    for (const reference of references(node)) visit(reference)
    order.push(node)
  }
  visit(root)
  return order
}

/** Node ids a node depends on, across every shape the contract uses. */
function references(node: BrepNode): string[] {
  const out: string[] = []
  const input = node.input
  if (typeof input === 'string') out.push(input)
  const inputs = node.inputs
  if (Array.isArray(inputs)) for (const value of inputs) if (typeof value === 'string') out.push(value)
  const loops = node.loops
  if (Array.isArray(loops)) {
    for (const loop of loops) {
      if (!Array.isArray(loop)) continue
      for (const value of loop) if (typeof value === 'string') out.push(value)
    }
  }
  return out
}
