import { MAX_DOCUMENT_CHARACTERS } from '../../core/directDocumentLimits'
import { stringifyMeshJson } from '../../exchange/meshJson'
import type { SolidInstanceBatchCache } from '../../kernel/solidInstanceBatchCache'
import { resolveSolidInstances } from '../../kernel/solidInstances'
import { isCoordinate } from './coordinates'
import type { DirectBody, DirectDocument } from './model'
import { serializeDirectDocument } from './serialization'

/** Geometry of linked bodies that is already checked, by body. */
export type ReusableGeometry = ReadonlyMap<string, Pick<DirectBody, 'mesh' | 'brep'>>

/** Text of a body once each of its numbers takes as much room as a number can.
 * A transformed float may serialize much longer than an integer source value.
 * 24 digits plus JSON quotes conservatively covers every finite JSON number. */
const longestText = (body: DirectBody) =>
  JSON.stringify(JSON.parse(stringifyMeshJson(body)), (_key, value) =>
    typeof value === 'number' ? '0'.repeat(24) : value,
  ).length

/** Bound expansion before allocating geometry: a small reference document must not
 * multiply a large source into an unbounded set of materialized copies. */
function checkExpandedSize(d: DirectDocument) {
  const sizes = new Map(d.bodies.filter(body => !body.instance).map(body => [body.id, longestText(body)]))
  // Use the same bound for full and compact input so every accepted state can
  // be restored from its compact history representation.
  let expanded = serializeDirectDocument(d).length
  for (const { instance } of d.bodies)
    if (instance) {
      expanded += sizes.get(instance.sourceId) ?? 0
      if (expanded > MAX_DOCUMENT_CHARACTERS) throw Error('Expanded instance document exceeds 64 MB.')
    }
}

/** Gives every linked body the geometry of its source. The geometry in `reuse` is attached by the
 * returned function, after the rest of the document has been normalized. */
export function resolveLinkedBodies(
  d: DirectDocument,
  cache?: SolidInstanceBatchCache,
  reuse?: ReusableGeometry,
): (document: DirectDocument) => DirectDocument {
  if (!d.bodies.some(body => body.instance)) return document => document
  checkExpandedSize(d)
  d.bodies = resolveSolidInstances(d, cache, reuse).bodies
  const reused: [number, DirectBody['mesh'], DirectBody['brep']][] = []
  for (const [i, body] of d.bodies.entries()) {
    if (!body.instance) continue
    if (reuse?.has(body.id)) {
      reused.push([i, body.mesh, body.brep])
      body.mesh = { positions: [], indices: [] } as unknown as DirectBody['mesh']
      if (body.brep) body.brep = null as never
      continue
    }
    const { positions } = body.mesh
    for (let j = 0; j < positions.length; j++)
      if (!isCoordinate(positions[j])) throw Error('Instance placement exceeds document coordinate bounds.')
  }
  return document => {
    for (const [i, mesh, brep] of reused) {
      const body = document.bodies[i]!
      body.mesh = mesh
      if (brep) body.brep = brep
    }
    return document
  }
}
