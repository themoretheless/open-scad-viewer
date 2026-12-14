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
import { resolveSolidInstances } from '../solidInstances'
import { stringifyMeshJson } from '../../exchange/meshJson'
import { isGearStock } from '../../app/directFeatureHistory'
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

type Occurrence = Pick<DirectBody, 'name' | 'id'> & { instance: NonNullable<DirectBody['instance']> }
type Definition = DirectBody | Occurrence

/** The receiving editor validates and materializes linked bodies on open.
 * Avoid building them once here and then again at the JSON boundary. */
export function exactSolidDocumentText(nodes: readonly BrepNode[], roots: readonly ExactSolidRoot[]): string {
  return stringifyMeshJson({ version: 1, sketches: [], bodies: definitions(nodes, roots) })
}

/** Standalone callers need a world-space B-rep and indexed mesh for every part. */
export function buildExactSolidBodies(nodes: readonly BrepNode[], roots: readonly ExactSolidRoot[]): DirectBody[] {
  const parts = definitions(nodes, roots)
  const sources = new Map<string, DirectBody>()
  const bodies = parts.map(part => {
    if ('mesh' in part) {
      sources.set(part.id, part)
      return part
    }
    // The instance resolver replaces this temporary view with owned buffers.
    return { ...part, mesh: sources.get(part.instance.sourceId)!.mesh }
  })
  if (sources.size === bodies.length) return bodies
  return resolveSolidInstances({ version: 1, bodies, sketches: [] }).bodies
}

function definitions(nodes: readonly BrepNode[], roots: readonly ExactSolidRoot[]): Definition[] {
  const byId = new Map(nodes.map(node => [node.id, node]))
  if (byId.size !== nodes.length) throw Error('Expected unique node identifiers in the exact graph.')
  const prototypes = new Map<string, { sourceId: string; inverse: number[][] }>()
  return roots.map((root): Definition => {
    if ('inexact' in root) throw new InexactSolidError(root.name, root.inexact)
    const reachable = reachableFrom(byId, root.id)
    if (reachable.length > MAX_NODES)
      throw Error(
        `"${root.name}" needs ${reachable.length} exact operations, more than the ${MAX_NODES} a NURBS document allows.`,
      )
    const shared = gearPlacement(reachable)
    if (shared) {
      const first = prototypes.get(shared.id)
      if (first) {
        const matrix = compose(shared.placement, first.inverse)
        if (proper(matrix))
          return { id: crypto.randomUUID(), name: root.name, instance: { sourceId: first.sourceId, matrix } }
      }
    }
    const body = buildExactSolidBody(reachable, root.id, root.name)
    if (shared && !prototypes.has(shared.id)) {
      const inverse = invertMatrixF64(shared.placement.flat())
      if (inverse)
        prototypes.set(shared.id, {
          sourceId: body.id,
          inverse: shared.placement.map((_, i) => Array.from(inverse.slice(i * 4, i * 4 + 4))),
        })
    }
    return body
  })
}

// STEP AXIS2_PLACEMENT_3D represents a direct orthonormal frame. Never
// classify a mirrored gear (opposite helix) as an interchangeable rotation.
function proper(matrix: number[][]) {
  const xyz = [0, 1, 2]
  const m = (i: number, j: number) => matrix[i]![j]!
  const det = xyz.reduce((sum, i) => {
    const j = (i + 1) % 3,
      k = (i + 2) % 3
    return sum + m(0, i) * (m(1, j) * m(2, k) - m(1, k) * m(2, j))
  }, 0)
  return (
    matrix[3]!.every((v, k) => v === Number(k === 3)) &&
    matrix.every(row => row.every(Number.isFinite)) &&
    Math.abs(det - 1) <= 1e-12 &&
    xyz.every(i => xyz.every(j => Math.abs(xyz.reduce((v, k) => v + m(k, i) * m(k, j), 0) - Number(i === j)) <= 1e-12))
  )
}

// The original builder handles all other graphs and all noncanonical
// transforms, including symbolic values and malformed references.
function gearPlacement(nodes: readonly BrepNode[]) {
  const first = nodes[0]
  if (first?.op !== 'brep_gear') return
  let placement = [
    [1, 0, 0, 0],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ]
  for (let i = nodes.length - 1; i > 0; i--) {
    const node = nodes[i]!,
      m = node.matrix
    if (
      node.op !== 'transform' ||
      node.input !== nodes[i - 1]!.id ||
      Object.keys(node).length !== 4 ||
      !/^[A-Za-z][A-Za-z0-9_]{0,31}$/.test(node.id) ||
      !Array.isArray(m) ||
      m.length !== 4 ||
      !m.every(
        row => Array.isArray(row) && row.length === 4 && row.every(x => Number.isFinite(x) && Math.abs(x) <= 1e6),
      ) ||
      !proper(m)
    )
      return
    placement = compose(placement, m)
  }
  return proper(placement) ? { id: first.id, placement } : undefined
}

function compose(left: number[][], right: number[][]): number[][] {
  return left.map(row => right[0]!.map((_, j) => row.reduce((sum, value, k) => sum + value * right[k]![j]!, 0)))
}

function buildExactSolidBody(reachable: BrepNode[], root: string, name: string): DirectBody {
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
  // An input hint for the tooth form. The editing kernel still checks
  // every face, edge, trim and control against the actual model.
  const node = reachable.length === 1 ? reachable[0] : undefined
  const gear =
    node?.op === 'brep_gear'
      ? Object.fromEntries(
          Object.entries({
            kind: 'gear',
            module: node.module,
            teeth: node.teeth,
            height: node.height,
            pressureAngle: node.pressure_angle,
            helixAngle: node.helix_angle,
            herringbone: node.herringbone,
            internal: node.internal,
            bore: node.bore,
            rimWidth: node.rim_width,
            clearance: node.clearance,
            backlash: node.backlash,
          }).filter(([, v]) => v !== undefined),
        )
      : undefined
  return {
    id: crypto.randomUUID(),
    name,
    mesh: normalizePolygonMesh({ positions: mesh.positions, indices: mesh.indices }),
    brep: brep as unknown as NurbsBrep,
    ...(isGearStock(gear) && { gearRecipe: gear }),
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
function reachableFrom(byId: ReadonlyMap<string, BrepNode>, root: string): BrepNode[] {
  const seen = new Set<string>()
  const order: BrepNode[] = []
  const visiting = new Set<string>()
  const visit = (id: string) => {
    if (visiting.has(id)) throw Error('Cycle in the exact solid graph.')
    if (seen.has(id)) return
    if (visiting.size >= MAX_NODES) throw Error('The chain of exact operations exceeds the NURBS document limit.')
    visiting.add(id)
    const node = byId.get(id)
    if (!node) throw new Error(`Exact graph references a missing node ${id}.`)
    seen.add(id)
    for (const reference of references(node)) visit(reference)
    visiting.delete(id)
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
