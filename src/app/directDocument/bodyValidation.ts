import { materialChannelsValid } from '../../forma/paletteKernel.mjs'
import { BODY_MESH_TOO_LARGE, MAX_BODY_MESH_COMPONENTS } from '../../core/directDocumentLimits'
import { BrepInspectionCache } from '../../kernel/brepInspectionCache'
import { assertBrepMeshBounds } from '../../kernel/brepMeshBounds'
import type { NurbsBrep } from '../../kernel/geometry/brep'
import { normalizePolygonMesh, type PolygonMesh } from '../../kernel/geometry/polygon'
import { validSolidTexture } from '../../kernel/solidTexture'
import { isDirectExactFullRound } from '../directExactFullRound'
import { isFeatureHistory } from '../directFeatureHistory'
import { matchesDirectJournal } from '../directJournal'
import { validImportedThreads } from '../importedThreads'
import { validateLivePatternInput } from '../liveBodyPattern'
import { isCoordinate } from './coordinates'
import type { DirectBody, DirectMaterial } from './model'

// Lazy construction avoids initialization-order coupling between shared CAD chunks.
let inspectedBreps: BrepInspectionCache | undefined

function checkMaterial(material: DirectMaterial) {
  if (
    !material ||
    typeof material.name !== 'string' ||
    !material.name.length ||
    material.name.length > 100 ||
    typeof material.color !== 'string' ||
    !/^#[0-9a-f]{6}$/i.test(material.color) ||
    !materialChannelsValid(material.metallic, material.roughness, material.opacity) ||
    (material.texture !== undefined && !validSolidTexture(material.texture))
  )
    throw Error('Invalid body material.')
}

/** Each way to keep the history of a body excludes the others and needs its own geometry. */
function checkHistories(b: DirectBody) {
  if (b.importedThreads !== undefined && (!b.brep || b.instance || !validImportedThreads(b.importedThreads)))
    throw Error('Invalid imported threads.')
  if (
    b.directJournal !== undefined &&
    (!b.brep || b.instance || b.featureHistory || b.exactFullRound || !matchesDirectJournal(b.directJournal, b.brep))
  )
    throw Error('Invalid direct edit journal or conflicting body histories.')
  if (
    b.featureHistory !== undefined &&
    (!b.brep || b.instance || b.exactFullRound || !isFeatureHistory(b.featureHistory))
  )
    throw Error('Invalid B-rep feature history.')
  if (b.exactFullRound !== undefined && (!isDirectExactFullRound(b.exactFullRound) || b.brep || b.instance))
    throw new Error('Invalid Full Round body history.')
  if (b.livePattern !== undefined) {
    if (b.instance) throw Error('Live patterns require an independent source body.')
    validateLivePatternInput(b.livePattern, b.id)
  }
}

function checkMesh(mesh: PolygonMesh) {
  if (
    !mesh ||
    !Array.isArray(mesh.positions) ||
    !Array.isArray(mesh.indices) ||
    mesh.positions.length < 9 ||
    mesh.positions.length % 3 ||
    mesh.indices.length < 3 ||
    mesh.indices.length % 3
  )
    throw new Error('Invalid body mesh.')
  const { positions, indices } = mesh
  if (Math.max(positions.length, indices.length) > MAX_BODY_MESH_COMPONENTS) throw new Error(BODY_MESH_TOO_LARGE)
  const vertexCount = positions.length / 3
  for (let i = 0; i < positions.length; i++) if (!isCoordinate(positions[i])) throw new Error('Invalid body mesh.')
  for (let i = 0; i < indices.length; i++) {
    const v = indices[i]
    if (!Number.isInteger(v) || v < 0 || v >= vertexCount) throw new Error('Invalid body mesh.')
  }
  // JSON boundary: plain parsed arrays are boxed into typed views exactly once.
  normalizePolygonMesh(mesh)
}

function checkBrep(brep: NurbsBrep, mesh: PolygonMesh) {
  ;(inspectedBreps ??= new BrepInspectionCache()).inspect(brep)
  const { vertices, edges, loops, faces, shells, bodies } = brep
  if ([vertices, edges, loops, faces, shells, bodies].every(part => part.length === 0))
    throw new Error('An empty B-rep cannot be stored as a displayed body; remove the body entry.')
  if (faces.length === 0) throw new Error('Displayed body B-rep must include at least one face.')
  assertBrepMeshBounds(brep, mesh.positions)
}

export function validateBody(b: DirectBody): void {
  if (b.material !== undefined) checkMaterial(b.material)
  if (b.group !== undefined && (typeof b.group !== 'string' || b.group.length === 0 || b.group.length > 100))
    throw new Error('Invalid body group.')
  checkHistories(b)
  // A compact instance omits both caches. Partially supplied caches still fail validation.
  if (b.instance && b.mesh === undefined && b.brep === undefined) return
  checkMesh(b.mesh)
  if (b.brep) checkBrep(b.brep, b.mesh)
}
