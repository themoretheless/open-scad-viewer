import { stepLod0Cache, type CachedStepLod0Import, type CachedStepLod0Shell } from '../exchange/stepLod0Cache'
import type { ScannedStepEntity } from '../language/parserInputBudgets'
import type { TessellatedStepImport } from './cadStep'
import { importDirectStepLod0 } from './cadStepReplica'
import { assertBrepMeshBounds } from './brepMeshBounds'
import type { DirectStepV10Import } from './cadNurbsStep'
import { MAX_BODY_MESH_COMPONENTS } from '../core/directDocumentLimits'

const triangles = /^(?:COMPLEX_)?TRIANGULATED_(?:SURFACE_SET|FACE)$/
export const isStepReplica = (type: string) =>
  type === 'TESSELLATED_SOLID' || type === 'TESSELLATED_SHELL' || triangles.test(type)

export const readStepReplica = (text: string) =>
  stepLod0Cache.getDocument(text) ?? stepLod0Cache.putDocument(text, importDirectStepLod0(text))

export const replicaDiagnostics = (lod: CachedStepLod0Import) => [
  ...lod.diagnostics.map(item => `AP242 LOD-0 ${item.severity} ${item.code}: ${item.message}`),
  ...lod.schemaDiagnostics.map(item => `AP242 schema ${item.severity} ${item.code}: ${item.message}`),
]

export const replicaCacheKeys = (lod: CachedStepLod0Import) => ({
  lod0CacheKey: lod.cacheKey,
  lod0ShellCacheKeys: lod.lod0Shells.map(shell => shell.cacheKey),
})

/** A cached mesh is mutable. Do not share its typed arrays with an editable body. */
const detached = ({ mesh }: CachedStepLod0Shell) => ({
  positions: mesh.positions.slice(),
  indices: mesh.indices.slice(),
})

function vertexNormals(shell: CachedStepLod0Shell): number[] {
  const out: number[] = []
  for (const f of shell.faces ?? []) {
    // An absent table must not shift any following face's normal indices.
    // The original per-face tables are retained even when coverage is mixed.
    if (!f.normals.length) return []
    for (let i = 0; i < f.vertexCount; i++) {
      const n = f.normals[f.normals.length === 1 ? 0 : i]!
      out.push(n[0], n[1], n[2])
    }
  }
  return out
}

export function displayStepReplica(text: string, entities: ScannedStepEntity[]): TessellatedStepImport {
  const lod0 = readStepReplica(text)
  if (!lod0.lod0Shells.length || lod0.lod0Shells.length > 200) throw Error('STEP replica needs 1 to 200 display items.')
  const records = new Map(entities.map(e => [e.id, e]))
  const metadataLoss = replicaDiagnostics(lod0)
  if (entities.some(e => /COLOUR|STYLE|LAYER|TEXTURE/.test(e.type)))
    metadataLoss.push('AP242 replica styles, layers and textures are not applied to the mesh.')
  const bodies = lod0.lod0Shells.map((s, i) => ({
    id: crypto.randomUUID(),
    name: s.name.trim().slice(0, 100) || `STEP tessellated ${i + 1}`,
    mesh: detached(s),
  }))
  const presentation = lod0.lod0Shells.map(s => ({
    representationIdentity: lod0.cacheKey,
    itemIdentity: s.cacheKey,
    primitive: s.faces?.some(f => records.get(f.entityId)?.type.startsWith('COMPLEX_'))
      ? ('strips-and-fans' as const)
      : ('triangles' as const),
    normals: vertexNormals(s),
    colors: [],
    layers: [],
    textureCoordinates: [],
    source: records.get(s.shellEntityId)?.source ?? `#${s.shellEntityId}`,
  }))
  return { bodies, presentation, metadataLoss, lod0 }
}

/** Require a bijection to the complete unplaced body set. A replica in
 * definition space must never stand in for a transformed occurrence. */
export function retainedPreview(lod: CachedStepLod0Import, { model, document }: DirectStepV10Import) {
  const pending = new Set(lod.exactBrepEntityIds)
  if (
    !pending.size ||
    pending.size !== model.bodies.length ||
    pending.size !== lod.lod0Shells.length ||
    document.operatorIdentities.length ||
    document.occurrenceIdentities.length > 1 ||
    model.shells.some(s => !s.closed)
  )
    throw Error('No unique replica for every retained body in the same placement.')
  let points = 0,
    triangles = 0
  for (const shell of lod.lod0Shells) {
    if (shell.exactBrepEntityIds.length !== 1 || !pending.delete(shell.exactBrepEntityIds[0]!))
      throw Error('Missing, ambiguous or duplicate STEP replica link.')
    points += shell.mesh.positions.length
    triangles += shell.mesh.indices.length
  }
  if (points > MAX_BODY_MESH_COMPONENTS || triangles > MAX_BODY_MESH_COMPONENTS)
    throw Error('AP242 LOD-0 exceeds the direct document mesh budget.')
  const positions = new Float64Array(points),
    indices = new Uint32Array(triangles)
  let v = 0,
    t = 0
  for (const shell of lod.lod0Shells) {
    positions.set(shell.mesh.positions, v)
    for (const index of shell.mesh.indices) indices[t++] = index + v / 3
    v += shell.mesh.positions.length
  }
  assertBrepMeshBounds(model, positions)
  return { positions, indices }
}
