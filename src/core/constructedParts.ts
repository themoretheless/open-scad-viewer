/**
 * Parts of a body are named by their geometry, so every part of a box that
 * grows gets a new name. The step of the program that builds the box stays the
 * same, and builds the same parts in the same order: the place in that step is
 * the common ancestor of the old and the new name. These places are kept next
 * to the exact body, which knows nothing of the program.
 */
import { sha256Hex } from './sha256'
import { topoIdFromText, type RustChangeSet, type TopoId, type TopologyChange } from './topologyLineage'

type Place = readonly [place: number, name: TopoId]
const PARTS = { face: 'faces', edge: 'edges' } as const
type Part = keyof typeof PARTS

/** A body that one step of a program built without another body. */
export interface ConstructedBody {
  readonly step: string
  /** Fingerprint of how the parts are joined; sizes play no part in it. */
  readonly structure: string
  /** Parts that live on in the snapshot; all of its own when they are left out. */
  readonly faces?: readonly Place[]
  readonly edges?: readonly Place[]
}

interface NamedBody {
  readonly edges: readonly { readonly vertices: readonly number[]; readonly degenerate?: boolean }[]
  readonly loops: readonly { readonly coedges: readonly { readonly edge: number; readonly reversed: boolean }[] }[]
  readonly faces: readonly { readonly outer: number; readonly holes: readonly number[] }[]
  readonly topologyIds?: Readonly<Record<'faces' | 'edges', readonly TopoId[]>> & { readonly changeSet?: RustChangeSet }
}

const structureOf = ({ edges, loops, faces }: NamedBody) =>
  sha256Hex(
    JSON.stringify([
      edges.map(({ vertices, degenerate }) => (degenerate ? [...vertices, 0] : vertices)),
      loops.map(({ coedges }) => coedges.map(({ edge, reversed }) => (reversed ? -1 - edge : edge))),
      faces.map(({ outer, holes }) => [outer, ...holes]),
    ]),
  ).slice(0, 16)

/**
 * The built bodies whose parts are found in a body or among the ancestors of
 * its parts. `built` lists them by step; the body itself may be one of them.
 */
export function constructedBodies(body: NamedBody, built: Iterable<readonly [string, NamedBody]>): ConstructedBody[] {
  const ids = body.topologyIds
  if (!ids) return []
  const known = new Set<TopoId>([...ids.faces, ...ids.edges])
  for (const change of ids.changeSet?.changes ?? []) for (const parent of change.parents) known.add(parent)
  const result: ConstructedBody[] = []
  for (const [step, source] of built) {
    if (source === body) {
      result.push({ step, structure: structureOf(source) })
      continue
    }
    const living = (part: 'faces' | 'edges') =>
      (source.topologyIds?.[part] ?? []).flatMap((name, place): Place[] => (known.has(name) ? [[place, name]] : []))
    const [faces, edges] = [living('faces'), living('edges')]
    if (faces.length || edges.length) result.push({ step, structure: structureOf(source), faces, edges })
  }
  return result
}

/** The places as ancestors of the names, in the form of the other changes of a body. */
export function constructionChanges(
  bodies: readonly ConstructedBody[],
  own: Readonly<Record<'faces' | 'edges', readonly TopoId[]>>,
): TopologyChange[] {
  return bodies.flatMap(({ step, structure, ...listed }) =>
    (Object.keys(PARTS) as Part[]).flatMap(part => {
      const all = listed.faces || listed.edges ? (listed[PARTS[part]] ?? []) : [...own[PARTS[part]].entries()]
      return all.map(([place, name]) => {
        const occurrence = `${step}\n${structure}\n${place}`
        return {
          kind: 'modified' as const,
          topoKind: part,
          parents: [topoIdFromText(occurrence, part)],
          children: [name],
          provenance: { operation: 'construction', operand: null, occurrence },
          role: part,
          anchor: null,
        }
      })
    }),
  )
}
