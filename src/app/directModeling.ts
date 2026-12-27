import { matchesDirectJournal } from './directJournal'
import { validImportedThreads } from './importedThreads'
import { isFeatureHistory, type DirectFeatureHistory } from './directFeatureHistory'
import { assertBrepMeshBounds } from '../kernel/brepMeshBounds'
import { materialChannelsValid } from '../forma/paletteKernel.mjs'
import { validSolidTexture, type SolidTexture } from '../kernel/solidTexture'
import { historyTransition } from '../forma/paletteKernel.mjs'
import { validateDirectGroups } from './directGroupHierarchy'
import { isDirectExactFullRound } from './directExactFullRound'
import { countOperation } from '../dev/operationCounters'
import { packHistoryText, unpackHistoryText, sweepHistoryTextPool, type HistoryText } from './historyText'
import { qualifySourceBodyRecord, type SourceBodyRecord } from '../kernel/sourceBodyArchive'
import { withEditableSketchPath } from './editableSketchPath'
import type { BezierPathJson } from '../kernel/geometry/path2d'
import { validCurveOffsetRegion } from '../kernel/curveOffsetRegion'
import { validCurveOffsetConstruction } from '../kernel/curveOffsetConstruction'
import { extrudeSketchProfile } from './directExtrusion'
import { withRetainedProfile } from './retainedSketchProfile'
import { validateBrepProfile, type BrepProfile } from '../kernel/geometry/brepProfile'
import { SolidInstanceBatchCache } from '../kernel/solidInstanceBatchCache'
import { cloneDocumentTree } from './documentClone'
import { sameMeshJson } from '../exchange/sameMeshJson'
import { resolveSolidInstances, type SolidInstanceLink } from '../kernel/solidInstances'
import { sketchDimensions, type SketchDimension } from './directDimensions'
import { validateSketchConstraints, type SketchConstraint } from './sketchConstraints'
import {
  pruneSketchCurveConstraints,
  validateSketchCurveConstraints,
  type SketchCurveConstraint,
} from './sketchCurveConstraints'
import { callGeometryRust } from '../kernel/geometry/kernel'
import { validatePivots, validCPlane, type DirectCPlane, type DirectPivot } from './directPivots'
import { BODY_MESH_TOO_LARGE, MAX_DOCUMENT_CHARACTERS, MAX_BODY_MESH_COMPONENTS } from '../core/directDocumentLimits'
export { MAX_DOCUMENT_CHARACTERS } from '../core/directDocumentLimits'
import { sampleCurve, dot3, type AnalyticCurve, type SketchPlane } from './directSketchGeometry'
import { extrudePolygonProfile, normalizePolygonMesh, type PolygonMesh } from '../kernel/geometry/polygon'
import { stringifyMeshJson } from '../exchange/meshJson'
import { validateNurbsCurve } from '../kernel/nurbsCurve'
import { validateNurbsSurface } from '../kernel/nurbsSurface'
import type { SolidNurbsCurve, SolidNurbsSurface } from '../kernel/solidNurbs'
import type { NurbsBrep } from '../kernel/geometry/brep'
import type { DirectStepDisplay, DirectStepSceneProduct, DirectStepSceneTree } from '../kernel/cadNurbsStep'
import { BrepInspectionCache } from '../kernel/brepInspectionCache'
import { parseDocumentLengthUnit, type DocumentLengthUnit } from './documentUnits'
import { validateLivePatternInput } from './liveBodyPattern'
import { isValidPinnedMeasurements, type PinnedMeasurement } from './pinnedMeasurements'
import { validateSlotDefinition, type SlotDefinition } from './sketchPrimitives'

export type Point2 = [number, number]
export interface DirectSketch {
  group?: string
  id: string
  name: string
  points: Point2[]
  closed: boolean
  editablePath?: BezierPathJson
  retainedProfile?: BrepProfile
  analytic?: AnalyticCurve
  plane?: SketchPlane
  supportBodyId?: string
  dimensions?: SketchDimension[]
  constraints?: SketchConstraint[]
  curveConstraints?: SketchCurveConstraint[]
  /** Centre-line definition of an exact slot (retained profile), so its length and width stay editable. */
  slot?: SlotDefinition
}
/** `group` names a flat, optional grouping shown in the scene list. Bodies built from
 * source share one, so a rebuild can be recognised, replaced or deleted as a unit. */
export interface DirectMaterial {
  name: string
  color: string
  metallic?: number
  roughness?: number
  opacity?: number
  texture?: SolidTexture
}
export interface DirectBody {
  id: string
  name: string
  mesh: PolygonMesh
  brep?: NurbsBrep
  group?: string
  material?: DirectMaterial
  instance?: SolidInstanceLink
  livePattern?: import('./liveBodyPattern').LiveBodyPattern
  /** Native Full Round history; `mesh` is its display cache and `brep` is absent. */
  exactFullRound?: import('./directExactFullRound').DirectExactFullRound
  featureHistory?: DirectFeatureHistory
  gearRecipe?: Extract<import('../kernel/geometry/brep/directEdit').DirectStock, { kind: 'gear' }>
  directJournal?: import('../kernel/geometry/brep/directEdit').DirectDocument
  /** Threads that the imported STEP file names on faces of this body. */
  importedThreads?: import('./importedThreads').ImportedThread[]
}
/** A group owns the source its bodies were built from, so it stays editable and rebuildable. */
export interface DirectGroup {
  name: string
  source: string
  parent?: string
  /** Row-major affine placement relative to the parent group. */
  matrix?: number[][]
}
export interface DirectInterchangeMetadata {
  step?: {
    route: string
    retained: boolean
    refusalBoundary: string[]
    identityLoss: string[]
    metadataLoss: string[]
    definitionIdentities: string[]
    occurrenceIdentities: string[]
    productHierarchy: string[]
    externalReferences: string[]
    sceneTree?: DirectStepSceneTree
    display?: DirectStepDisplay
    xde?: DirectStepSceneProduct[]
    lod0CacheKey?: string
    lod0ShellCacheKeys?: string[]
  }
}
export interface DirectDocument {
  sourceBodies?: SourceBodyRecord[]
  version: 1
  blenderProjectId?: string
  units?: DocumentLengthUnit
  /** Picture that lights the Solid scene; absent for the plain light. */
  environment?: string
  pivots?: DirectPivot[]
  cplane?: DirectCPlane
  sketches: DirectSketch[]
  bodies: DirectBody[]
  curves?: SolidNurbsCurve[]
  surfaces?: SolidNurbsSurface[]
  groups?: DirectGroup[]
  interchange?: DirectInterchangeMetadata
  pinnedMeasurements?: PinnedMeasurement[]
}
export const emptyDirectDocument = (): DirectDocument => ({
  version: 1,
  sketches: [],
  bodies: [],
  curves: [],
  surfaces: [],
})
const clone = <T>(value: T): T => {
  countOperation('documentClones')
  return cloneDocumentTree(value)
}
const DEEP_JSON_NORMALIZATION = Symbol('deep JSON normalization')
/** Only for a freshly parsed, exclusively owned JSON tree, never caller-owned objects. */
function normalizeOwnedJson(value: unknown, depth = 0): unknown {
  if (depth > 64) throw DEEP_JSON_NORMALIZATION
  if (typeof value === 'number') return Number.isFinite(value) ? (value === 0 ? 0 : value) : null
  if (ArrayBuffer.isView(value)) return value
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i++) value[i] = normalizeOwnedJson(value[i], depth + 1)
  } else if (value !== null && typeof value === 'object') {
    const object = value as Record<string, unknown>
    for (const key of Object.keys(object)) object[key] = normalizeOwnedJson(object[key], depth + 1)
  }
  return value
}
const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && Math.abs(v) <= 1e6

// Lazy construction avoids initialization-order coupling between shared CAD chunks.
let inspectedBreps: BrepInspectionCache | undefined

/** localStorage holds about 5 MB per origin; bigger documents are kept in memory only. */
export const MAX_DRAFT_CHARACTERS = 4_000_000
export const MAX_DIRECT_INSTANCES = 1000

/** Persist each independent shape once; linked bodies retain identity and placement. */
export function serializeDirectDocument(document: DirectDocument): string {
  return stringifyMeshJson({
    ...document,
    bodies: document.bodies.map(body => {
      if (!body.instance) return body
      const { mesh: _mesh, brep: _brep, ...linked } = body
      return linked
    }),
  })
}

/** Draft form: the serialization without empty top-level `curves`/`surfaces`. With the full
 * `serialized` text of the same document, derives it without serializing geometry again. */
export function serializeDirectDraft(document: DirectDocument, serialized?: string): string {
  const record = document as unknown as Record<string, unknown>
  const strip = (key: string) =>
    (key === 'curves' || key === 'surfaces') && Array.isArray(record[key]) && !(record[key] as unknown[]).length
  const keys = Object.keys(document),
    first = keys.findIndex(strip)
  if (first < 0) return serialized ?? serializeDirectDocument(document)
  if (serialized !== undefined) {
    // The stripped keys normally sit in a short top-level tail (version, sketches, bodies, curves, surfaces, ...).
    const tailKeys = keys.slice(first)
    const tail = stringifyMeshJson(Object.fromEntries(tailKeys.map(k => [k, record[k]])))
    const kept = stringifyMeshJson(Object.fromEntries(tailKeys.filter(k => !strip(k)).map(k => [k, record[k]])))
    if (tail.length <= serialized.length && serialized.endsWith(tail.slice(1))) {
      const prefix = serialized.slice(0, serialized.length - tail.length + 1)
      if (prefix === '{') return kept
      return kept === '{}' ? prefix.slice(0, -1) + '}' : prefix + kept.slice(1)
    }
  }
  const persisted: Record<string, unknown> = { ...record }
  for (const key of keys) if (strip(key)) delete persisted[key]
  return serializeDirectDocument(persisted as unknown as DirectDocument)
}

function* directDocumentValidation(
  text: string,
  instanceCache?: SolidInstanceBatchCache,
  reuseInstances?: ReadonlyMap<string, Pick<DirectBody, 'mesh' | 'brep'>>,
): Generator<void, DirectDocument> {
  // In-memory bound only; the browser draft has its own, smaller quota (see persist in DirectModeler).
  if (text.length > MAX_DOCUMENT_CHARACTERS) throw new Error('Document exceeds 64 MB.')
  const d = JSON.parse(text) as DirectDocument
  if (
    !d ||
    d.version !== 1 ||
    !Array.isArray(d.sketches) ||
    !Array.isArray(d.bodies) ||
    d.sketches.length + d.bodies.length > 200 + MAX_DIRECT_INSTANCES
  )
    throw new Error('Invalid direct modeling document.')
  if (
    d.blenderProjectId !== undefined &&
    (typeof d.blenderProjectId !== 'string' || !d.blenderProjectId.trim() || d.blenderProjectId.length > 100)
  )
    throw Error('Invalid Blender project identity.')
  if (d.units !== undefined) parseDocumentLengthUnit(d.units)
  // An unknown name only means the plain light, so projects survive a changed set of pictures.
  if (d.environment !== undefined && (typeof d.environment !== 'string' || d.environment.length > 100))
    throw Error('Invalid scene environment.')
  if (d.pinnedMeasurements !== undefined && !isValidPinnedMeasurements(d.pinnedMeasurements))
    throw Error('Invalid pinned measurements.')
  if (d.sourceBodies !== undefined && (!Array.isArray(d.sourceBodies) || d.sourceBodies.length > 200))
    throw Error('Invalid source Body collection.')
  const sourceCount = d.sourceBodies?.length ?? 0
  let instanceCount = 0
  for (const body of d.bodies) if (body?.instance) instanceCount++
  if (instanceCount > MAX_DIRECT_INSTANCES || d.sketches.length + d.bodies.length - instanceCount + sourceCount > 200)
    throw Error(
      'Invalid direct modeling document: supports at most 200 independent bodies/sketches and 1000 linked instances.',
    )
  d.curves ??= []
  d.surfaces ??= []
  if (d.interchange) {
    const step = d.interchange.step
    const validStepStrings = (values: unknown) => {
      if (!Array.isArray(values) || values.length > 1024) return false
      for (let i = 0; i < values.length; i++) {
        const value = values[i]
        if (typeof value !== 'string' || value.length > 4096) return false
      }
      return true
    }
    const validStepJson = (value: unknown, depth = 0): boolean => {
      if (depth > 24) return false
      if (value === null || typeof value === 'boolean') return true
      if (typeof value === 'number') return Number.isFinite(value)
      if (typeof value === 'string') return value.length <= 4096
      if (Array.isArray(value)) return value.length <= 300_000 && value.every(item => validStepJson(item, depth + 1))
      if (value && typeof value === 'object') return Object.values(value).every(item => validStepJson(item, depth + 1))
      return false
    }
    const validScene =
      step?.sceneTree === undefined ||
      (step.sceneTree.kind === 'stepScene' &&
        Array.isArray(step.sceneTree.products) &&
        step.sceneTree.products.length <= 1024 &&
        !!step.sceneTree.unsupported &&
        Array.isArray(step.sceneTree.unsupported.presentation) &&
        Array.isArray(step.sceneTree.unsupported.xde) &&
        validStepJson(step.sceneTree))
    const validDisplay =
      step?.display === undefined ||
      (!!step.display &&
        Array.isArray(step.display.products) &&
        Array.isArray(step.display.bodies) &&
        Array.isArray(step.display.faces) &&
        validStepJson(step.display))
    const validXde =
      step?.xde === undefined || (Array.isArray(step.xde) && step.xde.length <= 1024 && validStepJson(step.xde))
    const validCacheKeys =
      (step?.lod0CacheKey === undefined || /^[0-9a-f]{64}$/.test(step.lod0CacheKey)) &&
      (step?.lod0ShellCacheKeys === undefined ||
        (Array.isArray(step.lod0ShellCacheKeys) &&
          step.lod0ShellCacheKeys.length <= 1024 &&
          step.lod0ShellCacheKeys.every(key => /^[0-9a-f]{64}$/.test(key))))
    if (
      step &&
      (typeof step.route !== 'string' ||
        typeof step.retained !== 'boolean' ||
        !validStepStrings(step.refusalBoundary) ||
        !validStepStrings(step.identityLoss) ||
        !validStepStrings(step.metadataLoss) ||
        !validStepStrings(step.definitionIdentities) ||
        !validStepStrings(step.occurrenceIdentities) ||
        !validStepStrings(step.productHierarchy) ||
        !validStepStrings(step.externalReferences) ||
        !validScene ||
        !validDisplay ||
        !validXde ||
        !validCacheKeys)
    ) {
      throw Error('Invalid interchange metadata.')
    }
  }
  if (!Array.isArray(d.curves) || !Array.isArray(d.surfaces) || d.curves.length + d.surfaces.length > 128)
    throw new Error('Invalid Solid NURBS collection.')
  validateDirectGroups(d.groups)
  const ids = new Set<string>()
  const checkObjectIdentity = (item: { id: string; name: string; group?: string }) => {
    if (
      !item ||
      typeof item.id !== 'string' ||
      ids.has(item.id) ||
      typeof item.name !== 'string' ||
      item.name.length > 100
    )
      throw new Error('Invalid object identity.')
    if (item.group !== undefined && (typeof item.group !== 'string' || !item.group.length || item.group.length > 100))
      throw new Error('Invalid object group.')
    ids.add(item.id)
  }
  for (let i = 0; i < d.sketches.length; i++) checkObjectIdentity(d.sketches[i]!)
  for (let i = 0; i < d.bodies.length; i++) checkObjectIdentity(d.bodies[i]!)
  for (let i = 0; i < d.curves.length; i++) checkObjectIdentity(d.curves[i]!)
  for (let i = 0; i < d.surfaces.length; i++) checkObjectIdentity(d.surfaces[i]!)
  const validVec3 = (p: unknown): p is [number, number, number] =>
    Array.isArray(p) && p.length === 3 && finite(p[0]) && finite(p[1]) && finite(p[2])
  const validPoints2d = (pts: unknown): boolean => {
    if (!Array.isArray(pts)) return false
    for (let i = 0; i < pts.length; i++) {
      const p = pts[i]
      if (!Array.isArray(p) || p.length !== 2 || !finite(p[0]) || !finite(p[1])) return false
    }
    return true
  }
  for (const source of d.sourceBodies ?? []) {
    checkObjectIdentity(source)
    qualifySourceBodyRecord(source)
    yield
  }
  for (const s of d.sketches) {
    if (s.supportBodyId !== undefined && (typeof s.supportBodyId !== 'string' || s.supportBodyId.length > 200))
      throw new Error('Invalid sketch support body.')
    if (s.editablePath !== undefined) Object.assign(s, withEditableSketchPath(s, s.editablePath))
    if (s.slot !== undefined) {
      if (!s.retainedProfile) throw Error('A slot definition needs an exact slot profile.')
      validateSlotDefinition(s.slot)
    }
    if (s.retainedProfile) {
      if (s.analytic || s.constraints?.length || (s.editablePath && s.dimensions?.length))
        throw Error('Retained profiles cannot carry polygon constraints or a second analytic definition.')
      const profile = validateBrepProfile(s.retainedProfile.loops, 'material-left', s.retainedProfile.toleranceMm)
      const next = withRetainedProfile(s, profile)
      Object.assign(s, next)
      if (!next.slot) delete s.slot
    }
    if (s.analytic) {
      s.points = sampleCurve(s.analytic)
      s.closed = s.analytic.kind === 'circle'
    }
    if (s.plane) {
      const { origin, u, v } = s.plane
      if (
        !validVec3(origin) ||
        !validVec3(u) ||
        !validVec3(v) ||
        Math.abs(dot3(u, u) - 1) > 1e-6 ||
        Math.abs(dot3(v, v) - 1) > 1e-6 ||
        Math.abs(dot3(u, v)) > 1e-6
      )
        throw new Error('Invalid sketch workplane.')
    }
    if (
      typeof s.closed !== 'boolean' ||
      !Array.isArray(s.points) ||
      s.points.length < 2 ||
      s.points.length > (s.retainedProfile || s.editablePath ? 8192 : 512) ||
      (s.closed && s.points.length < 3) ||
      !validPoints2d(s.points)
    )
      throw new Error('Invalid sketch.')
    if (s.dimensions !== undefined) {
      if (!Array.isArray(s.dimensions)) throw Error('Invalid sketch dimensions.')
      for (const dim of s.dimensions) {
        if (
          dim &&
          typeof dim === 'object' &&
          'expression' in dim &&
          dim.expression !== undefined &&
          (typeof dim.expression !== 'string' || !dim.expression.trim() || dim.expression.length > 256)
        ) {
          throw Error('Invalid sketch dimension expression.')
        }
      }
      sketchDimensions(s)
    }
    validateSketchConstraints(s)
    yield
  }
  d.sketches = pruneSketchCurveConstraints(d.sketches)
  for (const s of d.sketches) validateSketchCurveConstraints(s, d.sketches)
  for (const b of d.bodies) {
    if (
      b.material !== undefined &&
      (!b.material ||
        typeof b.material.name !== 'string' ||
        !b.material.name.length ||
        b.material.name.length > 100 ||
        typeof b.material.color !== 'string' ||
        !/^#[0-9a-f]{6}$/i.test(b.material.color))
    )
      throw Error('Invalid body material.')
    if (b.material && !materialChannelsValid(b.material.metallic, b.material.roughness, b.material.opacity))
      throw Error('Invalid body material.')
    if (b.material?.texture !== undefined && !validSolidTexture(b.material.texture))
      throw Error('Invalid body material.')
    if (b.group !== undefined && (typeof b.group !== 'string' || b.group.length === 0 || b.group.length > 100)) {
      throw new Error('Invalid body group.')
    }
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
    // A compact instance omits both caches. Partially supplied caches still fail validation.
    if (b.instance && b.mesh === undefined && b.brep === undefined) {
      yield
      continue
    }
    const m = b.mesh
    if (
      !m ||
      !Array.isArray(m.positions) ||
      !Array.isArray(m.indices) ||
      m.positions.length < 9 ||
      m.positions.length % 3 ||
      m.indices.length < 3 ||
      m.indices.length % 3
    )
      throw new Error('Invalid body mesh.')
    if (Math.max(m.positions.length, m.indices.length) > MAX_BODY_MESH_COMPONENTS) throw new Error(BODY_MESH_TOO_LARGE)
    const pos = m.positions,
      idx = m.indices,
      vertexCount = pos.length / 3
    for (let i = 0; i < pos.length; i++) if (!finite(pos[i])) throw new Error('Invalid body mesh.')
    for (let i = 0; i < idx.length; i++) {
      const v = idx[i]
      if (!Number.isInteger(v) || v < 0 || v >= vertexCount) throw new Error('Invalid body mesh.')
    }
    // JSON boundary: plain parsed arrays are boxed into typed views exactly once.
    normalizePolygonMesh(m)
    if (b.brep) {
      ;(inspectedBreps ??= new BrepInspectionCache()).inspect(b.brep)
      if (
        b.brep.vertices.length === 0 &&
        b.brep.edges.length === 0 &&
        b.brep.loops.length === 0 &&
        b.brep.faces.length === 0 &&
        b.brep.shells.length === 0 &&
        b.brep.bodies.length === 0
      )
        throw new Error('An empty B-rep cannot be stored as a displayed body; remove the body entry.')
      if (b.brep.faces.length === 0) throw new Error('Displayed body B-rep must include at least one face.')
      assertBrepMeshBounds(b.brep, m.positions)
    }
    yield
  }
  // Validate serialized caches first, then derive linked geometry from validated sources.
  const reused: Array<[number, DirectBody['mesh'], DirectBody['brep']]> = []
  if (d.bodies.some(body => body.instance)) {
    // Bound expansion before allocating geometry: a small reference document must not
    // multiply a large source into an unbounded set of materialized copies.
    const sourceSizes = new Map(
      d.bodies
        .filter(body => !body.instance)
        .map(body => [
          body.id,
          // A transformed float may serialize much longer than an integer source value.
          // 24 digits plus JSON quotes conservatively covers every finite JSON number.
          JSON.stringify(JSON.parse(stringifyMeshJson(body)), (_key, value) =>
            typeof value === 'number' ? '0'.repeat(24) : value,
          ).length,
        ]),
    )
    // Use the same bound for full and compact input so every accepted state can
    // be restored from its compact history representation.
    let expanded = serializeDirectDocument(d).length
    for (const body of d.bodies)
      if (body.instance) {
        expanded += sourceSizes.get(body.instance.sourceId) ?? 0
        if (expanded > MAX_DOCUMENT_CHARACTERS) throw Error('Expanded instance document exceeds 64 MB.')
      }
    d.bodies = resolveSolidInstances(d, instanceCache, reuseInstances).bodies
    for (let i = 0; i < d.bodies.length; i++) {
      const body = d.bodies[i]!
      if (!body.instance) continue
      if (reuseInstances?.has(body.id)) {
        // Already checked and normalized when it was resolved; attached after normalization below.
        reused.push([i, body.mesh, body.brep])
        body.mesh = { positions: [], indices: [] } as unknown as DirectBody['mesh']
        if (body.brep) body.brep = null as never
        continue
      }
      const pos = body.mesh.positions
      for (let j = 0; j < pos.length; j++)
        if (!finite(pos[j])) throw Error('Instance placement exceeds document coordinate bounds.')
    }
  }
  for (const item of d.curves) {
    validateNurbsCurve(item.curve)
    if (item.offsetRegion !== undefined && !validCurveOffsetRegion(item.offsetRegion))
      throw Error('Invalid offset loop membership.')
    if (item.offsetConstruction !== undefined && !validCurveOffsetConstruction(item.offsetConstruction))
      throw Error('Invalid offset construction evidence.')
    yield
  }
  for (const item of d.surfaces) {
    if (
      !Number.isInteger(item.segmentsU) ||
      item.segmentsU < 2 ||
      item.segmentsU > 64 ||
      !Number.isInteger(item.segmentsV) ||
      item.segmentsV < 2 ||
      item.segmentsV > 64
    )
      throw new Error('Invalid NURBS display tessellation.')
    validateNurbsSurface(item.surface)
    yield
  }
  // JSON.parse and newly sampled sketch points already have exclusive ownership.
  // Preserve JSON number normalization without serializing/copying the whole tree.
  if (d.cplane !== undefined && !validCPlane(d.cplane)) throw Error('Invalid construction plane.')
  const pivots = validatePivots(
    d.pivots,
    new Set(
      [...d.sketches, ...d.bodies, ...(d.curves ?? []), ...(d.surfaces ?? []), ...(d.sourceBodies ?? [])].map(
        o => (o as { id: string }).id,
      ),
    ),
  )
  if (pivots) d.pivots = pivots
  else delete d.pivots
  const attachReused = (doc: DirectDocument) => {
    for (const [i, mesh, brep] of reused) {
      const body = doc.bodies[i]!
      body.mesh = mesh
      if (brep) body.brep = brep
    }
    return doc
  }
  try {
    normalizeOwnedJson(d)
    return attachReused(d)
  } catch (error) {
    if (error !== DEEP_JSON_NORMALIZATION) throw error
    // This is a fast-path depth threshold, not a new document admission limit.
    // Keep the JSON round trip here: it also normalizes numbers (e.g. -0 → 0).
    return attachReused(JSON.parse(JSON.stringify(d)) as DirectDocument)
  }
}

/** `reuseInstances`: see `resolveSolidInstances`; only the worker's resident restore passes it. */
export function parseDirectDocument(
  text: string,
  instanceCache?: SolidInstanceBatchCache,
  reuseInstances?: ReadonlyMap<string, Pick<DirectBody, 'mesh' | 'brep'>>,
): DirectDocument {
  const validation = directDocumentValidation(text, instanceCache, reuseInstances)
  for (;;) {
    const step = validation.next()
    if (step.done) return step.value
  }
}

/** Same checks as the synchronous history/import route, yielding between objects.
 * A single B-rep inspection remains synchronous; no partially checked document escapes.
 */
export async function parseDirectDocumentAsync(
  text: string,
  options: {
    signal?: AbortSignal
    yieldControl?: () => Promise<void>
  } = {},
): Promise<DirectDocument> {
  const validation = directDocumentValidation(text)
  const yieldControl = options.yieldControl ?? (() => new Promise<void>(resolve => setTimeout(resolve, 0)))
  let sliceStarted = performance.now()
  try {
    for (;;) {
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError')
      const step = validation.next()
      if (step.done) return step.value
      if (performance.now() - sliceStarted >= 8) {
        await yieldControl()
        sliceStarted = performance.now()
      }
    }
  } finally {
    validation.return(undefined as never)
  }
}

/** Inactive snapshots retain compact text only; at most one current state owns geometry. */
type DirectSnapshot = HistoryText
const HISTORY_COLLECTIONS: ReadonlySet<string> = new Set(['sketches', 'bodies', 'curves', 'surfaces', 'sourceBodies'])
/** One collection item exactly as `serializeDirectDocument` writes it. */
const serializeDocumentItem = (key: string, item: unknown): string => {
  if (key === 'bodies' && item && typeof item === 'object' && (item as DirectBody).instance) {
    const { mesh: _mesh, brep: _brep, ...linked } = item as DirectBody
    return stringifyMeshJson(linked)
  }
  return stringifyMeshJson(item) ?? 'null'
}
const sameSnapshotText = (a: DirectSnapshot, b: DirectSnapshot): boolean => {
  if (a.characters !== b.characters) return false
  if (a.chunks.length === b.chunks.length) {
    let same = true
    for (let i = 0; i < a.chunks.length; i++)
      if (a.chunks[i] !== b.chunks[i]) {
        same = false
        break
      }
    if (same) return true
  }
  return unpackHistoryText(a) === unpackHistoryText(b)
}
/** A copy for the history to own. The geometry of a linked body follows from its source and is not a
 * part of any snapshot, so it stays the geometry of the published document: a large assembly holds
 * a thousand of these, and copying them blocks the page. */
function ownedItem(item: object): object {
  const { instance, mesh, brep } = item as Partial<DirectBody>
  if (!instance || !mesh) return cloneDocumentTree(item)
  const own = cloneDocumentTree({ ...item, mesh: null, ...(brep && { brep: null }) })
  return Object.assign(own, { mesh, ...(brep && { brep }) })
}
export class DirectHistory {
  private restoreGeneration = 0
  /** Synchronous commit/undo/redo re-validate on this thread; unchanged linked instances
   * reuse their transformed geometry instead of re-running the kernel for every instance. */
  private instanceCache = new SolidInstanceBatchCache()
  private textPool = new Map<string, string>()
  /** Serialized form of history-owned collection items, by object identity. Owned items never
   * escape (readers get copies), so an unchanged item is serialized and chunked once. */
  private fragments = new WeakMap<object, { text: string; chunks?: readonly string[] }>()
  /** Published item (UI document, worker result) -> the copy this history owns. Relies on
   * published documents not being mutated in place, the rule `canonicalText` already relies on. */
  private twins = new WeakMap<object, object>()
  private fragment(key: string, item: unknown): { text: string; chunks?: readonly string[] } {
    if (!item || typeof item !== 'object') return { text: serializeDocumentItem(key, item) }
    let entry = this.fragments.get(item)
    if (!entry) {
      entry = { text: serializeDocumentItem(key, item) }
      this.fragments.set(item, entry)
    }
    return entry
  }
  private pooled(part: string): string {
    let shared = this.textPool.get(part)
    if (shared === undefined) {
      shared = part
      this.textPool.set(part, shared)
    }
    return shared
  }
  /** The snapshot of `serializeDirectDocument(document)`, assembled from per-item fragments.
   * Chunk boundaries depend only on the items, so equal items share chunks across snapshots. */
  private pack(document: DirectDocument): DirectSnapshot {
    const record = document as unknown as Record<string, unknown>,
      chunks: string[] = []
    let characters = 0,
      glue = '{',
      first = true
    const flush = () => {
      if (glue) {
        chunks.push(this.pooled(glue))
        characters += glue.length
        glue = ''
      }
    }
    for (const key of Object.keys(record)) {
      const value = record[key]
      if (HISTORY_COLLECTIONS.has(key) && Array.isArray(value)) {
        glue += (first ? '' : ',') + JSON.stringify(key) + ':['
        for (let i = 0; i < value.length; i++) {
          if (i) glue += ','
          const entry = this.fragment(key, value[i])
          entry.chunks ??= packHistoryText(entry.text, this.textPool).chunks
          flush()
          for (const chunk of entry.chunks) chunks.push(chunk)
          characters += entry.text.length
        }
        glue += ']'
      } else {
        const text = stringifyMeshJson(value)
        if (text === undefined) continue
        glue += (first ? '' : ',') + JSON.stringify(key) + ':' + text
      }
      first = false
    }
    glue += '}'
    flush()
    return { chunks, characters }
  }
  /** `serializeDirectDocument(document)` through the fragment cache (no chunking). */
  private text(document: DirectDocument): string {
    const record = document as unknown as Record<string, unknown>,
      parts: string[] = []
    for (const key of Object.keys(record)) {
      const value = record[key]
      let text: string | undefined
      // A published copy serializes like the owned item it twins, whose text is usually cached.
      if (HISTORY_COLLECTIONS.has(key) && Array.isArray(value))
        text =
          '[' +
          value
            .map(item => this.fragment(key, (item && typeof item === 'object' && this.twins.get(item)) || item).text)
            .join(',') +
          ']'
      else text = stringifyMeshJson(value)
      if (text !== undefined) parts.push(JSON.stringify(key) + ':' + text)
    }
    return '{' + parts.join(',') + '}'
  }
  /** A history-owned copy of a validated document. Items this history already owns a copy of
   * (same published object, or equal to the current state's item with that id) are reused, so
   * committing a result that shares most objects with the previous state copies only the rest. */
  private adopt(loaded: DirectDocument): DirectDocument {
    countOperation('documentClones')
    const record = loaded as unknown as Record<string, unknown>,
      out: Record<string, unknown> = {}
    const current = this.current?.document as unknown as Record<string, unknown> | undefined
    for (const key of Object.keys(record)) {
      const value = record[key]
      if (!HISTORY_COLLECTIONS.has(key) || !Array.isArray(value)) {
        out[key] = cloneDocumentTree(value)
        continue
      }
      let known: Map<string, object> | undefined
      out[key] = value.map((item: unknown) => {
        if (!item || typeof item !== 'object') return cloneDocumentTree(item)
        let own = this.twins.get(item)
        if (own) return own
        if (!known) {
          known = new Map()
          const items = current?.[key]
          if (Array.isArray(items))
            for (const old of items as { id: string }[]) if (old && typeof old.id === 'string') known.set(old.id, old)
        }
        const previous = known.get((item as { id: string }).id)
        own = previous && sameMeshJson(previous, item) ? previous : ownedItem(item)
        this.twins.set(item, own)
        return own
      })
    }
    return out as unknown as DirectDocument
  }
  /** Links a fresh copy of the current state to the owned items it was copied from. */
  private twin(copy: DirectDocument, own: DirectDocument) {
    const a = copy as unknown as Record<string, unknown>,
      b = own as unknown as Record<string, unknown>
    for (const key of HISTORY_COLLECTIONS) {
      const published = a[key],
        owned = b[key]
      if (!Array.isArray(published) || !Array.isArray(owned) || published.length !== owned.length) continue
      for (let i = 0; i < published.length; i++) {
        const item = published[i],
          source = owned[i]
        if (!item || typeof item !== 'object' || !source || typeof source !== 'object') continue
        this.twins.set(item, source)
      }
    }
  }
  private sweep() {
    return sweepHistoryTextPool(this.textPool, [this.current, ...this.revisions])
  }
  private revisions: DirectSnapshot[] = []
  private cursor = 0
  private transition(operation: 'commit' | 'undo' | 'redo' | 'trim', retained = 0) {
    const previous = { chunks: this.current.chunks, characters: this.current.characters }
    const next = historyTransition(this.revisions, this.cursor, operation, previous, retained)
    if (!next) return false
    this.revisions = next.entries
    this.cursor = next.cursor
    return true
  }
  private current: DirectSnapshot & { document?: DirectDocument; ids?: string[]; restored?: DirectDocument }
  constructor(document = emptyDirectDocument()) {
    const text = stringifyMeshJson(document)
    const validated = parseDirectDocument(text, this.instanceCache)
    this.current = { ...this.pack(validated), document: validated }
  }
  private get currentDocument(): DirectDocument {
    const restored = this.current.restored
    if (restored && !this.current.document) {
      delete this.current.restored
      // The published result may have been mutated since (UI state should not be, but the
      // history must not depend on it): keep the copy only if it still serializes to the snapshot.
      const adopted = this.adopt(restored)
      if (this.text(adopted) === unpackHistoryText(this.current)) this.current.document = adopted
    }
    return (this.current.document ??= parseDirectDocument(unpackHistoryText(this.current), this.instanceCache))
  }
  /** Export identity is metadata: retain it across existing Undo/Redo states without adding a geometry edit. */
  ensureBlenderProjectId(): string {
    if (this.currentDocument.blenderProjectId) return this.currentDocument.blenderProjectId
    const id = crypto.randomUUID()
    const stamp = (snapshot: DirectSnapshot): DirectSnapshot => {
      const document = JSON.parse(unpackHistoryText(snapshot)) as DirectDocument
      if (document.blenderProjectId) return snapshot
      document.blenderProjectId = id
      return this.pack(document)
    }
    this.revisions = this.revisions.map(stamp)
    this.current = { ...stamp(this.current), document: { ...this.currentDocument, blenderProjectId: id } }
    this.sweep()
    return id
  }
  get document() {
    return clone(this.currentDocument)
  }
  /** Copies whose content is known to equal a snapshot: the UI document after a commit,
   * restore or `syncedDocument`. Autosave reuses the snapshot text instead of serializing. */
  private canonical = new WeakMap<object, DirectSnapshot>()
  /** The last registered copy: what the UI shows for the state it was registered with. */
  private published: DirectDocument | undefined
  private publish(copy: DirectDocument) {
    this.canonical.set(copy, this.current)
    this.published = copy
  }
  /** A fresh copy of the current state, registered as matching the current snapshot. */
  get syncedDocument() {
    const own = this.currentDocument,
      copy = clone(own)
    this.twin(copy, own)
    this.publish(copy)
    return copy
  }
  /** The published copy of the current state, to read and to send to a worker, never to change. */
  get view(): DirectDocument {
    const published = this.published
    return published && this.canonical.get(published) === this.current ? published : this.syncedDocument
  }
  /** The current state to build an edit from: its lists are new, its objects are the published
   * ones, so replace an object instead of changing it. Objects an edit leaves alone need no copy,
   * comparison or serialization when it is committed. */
  get draft(): DirectDocument {
    const out = { ...this.view } as Record<string, unknown>
    for (const key of Object.keys(out)) if (Array.isArray(out[key])) out[key] = [...(out[key] as unknown[])]
    return out as unknown as DirectDocument
  }
  /** Serialized current state when `document` is a registered copy of it (not mutated in place
   * afterwards, which UI state never is); otherwise undefined and the caller serializes. */
  canonicalText(document: object): string | undefined {
    const snapshot = this.canonical.get(document)
    return snapshot === this.current ? unpackHistoryText(snapshot) : undefined
  }
  /** Detached metadata projection: callers needing only identities do not copy geometry. */
  get objectIds(): string[] {
    // Async restore intentionally retains only a validated compact snapshot.
    // Reading identities must not resolve every linked instance on the UI thread.
    const d =
      this.current.document ?? this.current.restored ?? (JSON.parse(unpackHistoryText(this.current)) as DirectDocument)
    return [...d.bodies, ...d.sketches, ...(d.curves ?? []), ...(d.surfaces ?? []), ...(d.sourceBodies ?? [])].map(
      object => object.id,
    )
  }
  /** Immutable identity for consumers caching a committed snapshot across document copies. */
  get snapshotKey() {
    return unpackHistoryText(this.current)
  }
  /** Object identity of the current history state: it stays the same while that state moves
   * between the Undo, current and Redo positions, and differs for every committed edit. */
  get stateToken(): object {
    return this.current.chunks
  }
  get canUndo() {
    return this.cursor > 0
  }
  get canRedo() {
    return this.revisions.length - this.cursor > 0
  }
  get storageStats() {
    return {
      undoStates: this.cursor,
      redoStates: this.revisions.length - this.cursor,
      materializedStates: this.current.document ? 1 : 0,
      retainedCharacters: this.sweep(),
    }
  }
  commit(document: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    this.commitValidated(parseDirectDocument(this.commitText(document), this.instanceCache), validateChange)
  }
  /** `stringifyMeshJson(document)` for the authoritative parser, leaving out the cached geometry
   * of a linked instance when it equals the geometry the current state holds for that instance.
   * The parser rebuilds instance geometry from the source either way; omitting an unchanged
   * cache only skips serializing, parsing and re-checking geometry this history itself resolved.
   * A cache that differs from the current state is still sent and checked. */
  /** The text `commit(document)` hands to the authoritative parser, for a worker to parse instead.
   * An edit made here cannot bring a foreign cache, so new linked instances go without geometry too. */
  commitPayload(document: DirectDocument): string {
    return this.commitText(document, true)
  }
  /** Candidate linked body -> the published one whose cached geometry it was just found equal to. */
  private equalGeometry = new WeakMap<object, object>()
  /** Whether a candidate keeps the geometry of a published linked body. The answer is remembered
   * for `commitPayload` of the same candidate, which would otherwise compare every body again. */
  keepsGeometry(candidate: DirectBody, published: DirectBody): boolean {
    const same = sameMeshJson(
      { mesh: candidate.mesh, brep: candidate.brep },
      { mesh: published.mesh, brep: published.brep },
    )
    const owned = same ? this.twins.get(published) : undefined
    if (owned) this.equalGeometry.set(candidate, owned)
    return same
  }
  private commitText(document: DirectDocument, derivedNew = false): string {
    const current = (this.current.restored ? this.currentDocument : this.current.document) as unknown as
      Record<string, unknown> | undefined
    if (!current) return stringifyMeshJson(document)
    const parts: string[] = []
    for (const [key, value] of Object.entries(document)) {
      let text: string | undefined
      if (HISTORY_COLLECTIONS.has(key) && Array.isArray(value)) {
        const items = current[key]
        const owned = new Set<unknown>(Array.isArray(items) ? items : [])
        const known = new Map(key === 'bodies' ? (items as DirectBody[]).map(body => [body.id, body]) : [])
        text = `[${value.map(item => this.commitItemText(key, item, owned, known, derivedNew)).join(',')}]`
      } else text = stringifyMeshJson(value)
      if (text !== undefined) parts.push(JSON.stringify(key) + ':' + text)
    }
    return '{' + parts.join(',') + '}'
  }
  private commitItemText(
    key: string,
    item: unknown,
    owned: ReadonlySet<unknown>,
    known: ReadonlyMap<string, DirectBody>,
    derivedNew: boolean,
  ): string {
    if (!item || typeof item !== 'object') return stringifyMeshJson(item) ?? 'null'
    // A published copy of an owned item (not mutated in place, as `twins` assumes) is unchanged:
    // the snapshot already holds its text, without the derived geometry of a linked body.
    const own = this.twins.get(item)
    if (own && owned.has(own)) return this.fragment(key, own).text
    const body = item as DirectBody
    if (key !== 'bodies' || !body.instance || body.mesh === undefined) return stringifyMeshJson(item)
    const old = known.get(body.id)
    const same = old
      ? (derivedNew && this.equalGeometry.get(body) === old) ||
        (!!old.instance && sameMeshJson(old.mesh, body.mesh) && sameMeshJson(old.brep, body.brep))
      : derivedNew
    if (!same) return stringifyMeshJson(body)
    const { mesh: _mesh, brep: _brep, ...linked } = body
    return stringifyMeshJson(linked)
  }
  /** Commits a document the caller has just produced with `parseDirectDocument` and hands over:
   * the history keeps that object as its current state without re-serializing, re-parsing or
   * copying it. The caller must not keep or mutate it afterwards (read `document` instead). */
  commitParsed(document: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    this.commitValidated(document, validateChange)
  }
  /** Loader must run the authoritative parser; no history changes while it runs. */
  async commitAsync(
    load: () => Promise<DirectDocument>,
    validateChange?: (resolved: DirectDocument) => void,
  ): Promise<boolean> {
    const generation = ++this.restoreGeneration,
      base = this.current
    const loaded = await load()
    if (generation !== this.restoreGeneration || this.current !== base) return false
    this.commitValidated(this.adopt(loaded), validateChange)
    if (loaded.blenderProjectId === this.currentDocument.blenderProjectId) this.publish(loaded)
    return true
  }
  private commitValidated(next: DirectDocument, validateChange?: (resolved: DirectDocument) => void) {
    const base = this.current
    if (next.blenderProjectId === undefined) {
      const inherited = (this.current.document ?? (JSON.parse(unpackHistoryText(this.current)) as DirectDocument))
        .blenderProjectId
      if (inherited !== undefined) next.blenderProjectId = inherited
    }
    // UI policies (for example locked linked bodies) must see resolved geometry.
    // Give the policy its own copy so it cannot mutate the validated state.
    if (validateChange) validateChange(clone(next))
    if (this.current !== base) throw Error('History changed during commit validation.')
    const packed = this.pack(next)
    if (sameSnapshotText(packed, this.current)) return
    this.transition('commit')
    this.current = { ...packed, document: next }
    countOperation('historyCommits')
    // Count unique retained text, including the current snapshot. Keep at least
    // one undo state even when a single document exceeds the storage budget.
    while (this.transition('trim', this.sweep())) {
      /* trim excess revisions */
    }
  }
  private restore(direction: 'undo' | 'redo') {
    const d = this.revisions[direction === 'undo' ? this.cursor - 1 : this.cursor]
    if (d) {
      const document = parseDirectDocument(unpackHistoryText(d), this.instanceCache)
      this.transition(direction)
      this.current = { ...d, document }
    }
    return this.document
  }
  undo() {
    return this.restore('undo')
  }
  redo() {
    return this.restore('redo')
  }
  /** The loader must validate geometry with the authoritative parser. Startup
   * recovery replaces the baseline only if no intervening edit or cancellation occurred. */
  async resetAsync(load: () => Promise<DirectDocument>): Promise<boolean> {
    const generation = ++this.restoreGeneration,
      base = this.current
    const loaded = await load()
    if (generation !== this.restoreGeneration || this.current !== base) return false
    const document = this.adopt(loaded)
    this.current = { ...this.pack(document), document }
    this.revisions = []
    this.cursor = 0
    this.sweep()
    return true
  }
  cancelRestore() {
    this.restoreGeneration++
  }
  /** The loader must run the authoritative document parser (normally in a worker).
   * Keep both stacks intact until it succeeds against this exact history state. */
  async restoreAsync(direction: 'undo' | 'redo', load: (text: string) => Promise<DirectDocument>): Promise<boolean> {
    const generation = ++this.restoreGeneration,
      base = this.current
    const index = direction === 'undo' ? this.cursor - 1 : this.cursor
    const snapshot = this.revisions[index]
    if (!snapshot) return false
    const loaded = await load(unpackHistoryText(snapshot))
    if (generation !== this.restoreGeneration || this.current !== base || this.revisions[index] !== snapshot)
      return false
    // A response for another snapshot cannot move the stacks. Geometry validation
    // belongs to the loader; re-parsing here would block the main thread again.
    if (this.text(loaded) !== unpackHistoryText(snapshot)) throw Error('History restore returned a different document.')
    this.transition(direction)
    // Retain the compact snapshot plus the validated published result; a synchronous history
    // consumer that asks for geometry later adopts it (copying only items this history does
    // not already own) instead of re-parsing the snapshot on this thread.
    this.current = { ...snapshot, restored: loaded }
    this.publish(loaded)
    countOperation('historyRestores')
    return true
  }
}

export function extrudeDirectSketch(sketch: DirectSketch, height: number, id: string): DirectBody {
  if (sketch.retainedProfile) throw Error('Use the exact profile extrusion for retained curves.')
  if (!sketch.closed || sketch.points.length < 3) throw new Error('Close the contour before extrusion.')
  if (!finite(height) || height <= 0) throw new Error('Height must be positive.')
  const built = extrudePolygonProfile({ outer: sketch.points.map(p => [...p]) }, [0, 0, height])
  const count = built.positions.length / 3
  if (count > 300000) throw new Error('Sketch placement point budget exceeded.')
  const plane = sketch.plane
  const positions = new Float64Array(built.positions.length)
  if (!plane) {
    positions.set(built.positions)
  } else {
    const o = plane.origin,
      u = plane.u,
      v = plane.v
    const nx = u[1] * v[2] - u[2] * v[1]
    const ny = u[2] * v[0] - u[0] * v[2]
    const nz = u[0] * v[1] - u[1] * v[0]
    if (
      !Number.isFinite(o[0]) ||
      !Number.isFinite(o[1]) ||
      !Number.isFinite(o[2]) ||
      !Number.isFinite(u[0]) ||
      !Number.isFinite(u[1]) ||
      !Number.isFinite(u[2]) ||
      !Number.isFinite(v[0]) ||
      !Number.isFinite(v[1]) ||
      !Number.isFinite(v[2]) ||
      !Number.isFinite(nx) ||
      !Number.isFinite(ny) ||
      !Number.isFinite(nz)
    ) {
      throw new Error('Sketch geometry exceeds finite numeric range.')
    }
    const src = built.positions
    for (let j = 0; j < src.length; j += 3) {
      const x = src[j]!,
        y = src[j + 1]!,
        z = src[j + 2]!
      const wx = o[0] + x * u[0] + y * v[0] + z * nx
      const wy = o[1] + x * u[1] + y * v[1] + z * ny
      const wz = o[2] + x * u[2] + y * v[2] + z * nz
      if (!Number.isFinite(wx) || !Number.isFinite(wy) || !Number.isFinite(wz)) {
        throw new Error('Sketch geometry exceeds finite numeric range.')
      }
      positions[j] = wx
      positions[j + 1] = wy
      positions[j + 2] = wz
    }
  }
  return { id, name: sketch.name + ' · 3D', mesh: { positions, indices: built.indices.slice() } }
}

/** Author the sketch extrusion before deriving a display mesh. */
export const extrudeSketchBrep = (sketch: DirectSketch, height: number, baseZ = 0): NurbsBrep =>
  sketch.retainedProfile
    ? extrudeSketchProfile([sketch], height, baseZ)
    : callGeometryRust('brep_nurbs_sketch_extrude', { sketch, height, baseZ })

export function transformDirectPoints(points: number[][], delta: number[], angle: number, scale: number): number[][] {
  return callGeometryRust('cad_transform_points', { points, delta, angle, scale })
}

export { bodyPoints, directBodiesScad } from './directBodiesScad'
