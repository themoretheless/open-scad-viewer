import { MAX_DOCUMENT_CHARACTERS } from '../../core/directDocumentLimits'
import { validCurveOffsetConstruction } from '../../kernel/curveOffsetConstruction'
import { validCurveOffsetRegion } from '../../kernel/curveOffsetRegion'
import { validateNurbsCurve } from '../../kernel/nurbsCurve'
import { validateNurbsSurface } from '../../kernel/nurbsSurface'
import type { SolidInstanceBatchCache } from '../../kernel/solidInstanceBatchCache'
import type { SolidNurbsCurve, SolidNurbsSurface } from '../../kernel/solidNurbs'
import { qualifySourceBodyRecord } from '../../kernel/sourceBodyArchive'
import { validateDirectGroups } from '../directGroupHierarchy'
import { validatePivots, validCPlane } from '../directPivots'
import { parseDocumentLengthUnit } from '../documentUnits'
import { isValidPinnedMeasurements } from '../pinnedMeasurements'
import { pruneSketchCurveConstraints, validateSketchCurveConstraints } from '../sketchCurveConstraints'
import { validateBody } from './bodyValidation'
import { validateInterchange } from './interchangeValidation'
import { resolveLinkedBodies, type ReusableGeometry } from './linkedBodies'
import type { DirectDocument } from './model'
import { validateSketch } from './sketchValidation'

export const MAX_DIRECT_INSTANCES = 1000
const MAX_INDEPENDENT_OBJECTS = 200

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

/** Shape, size and settings of the whole document, before any of its objects is looked at. */
function checkDocument(d: DirectDocument) {
  if (
    !d ||
    d.version !== 1 ||
    !Array.isArray(d.sketches) ||
    !Array.isArray(d.bodies) ||
    d.sketches.length + d.bodies.length > MAX_INDEPENDENT_OBJECTS + MAX_DIRECT_INSTANCES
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
  const sources = d.sourceBodies
  if (sources !== undefined && (!Array.isArray(sources) || sources.length > MAX_INDEPENDENT_OBJECTS))
    throw Error('Invalid source Body collection.')
  let instances = 0
  for (const body of d.bodies) if (body?.instance) instances++
  const independent = d.sketches.length + d.bodies.length - instances + (sources?.length ?? 0)
  if (instances > MAX_DIRECT_INSTANCES || independent > MAX_INDEPENDENT_OBJECTS)
    throw Error(
      'Invalid direct modeling document: supports at most 200 independent bodies/sketches and 1000 linked instances.',
    )
}

interface NamedObject {
  id: string
  name: string
  group?: string
}

/** Every object of the document has its own identity, whatever collection holds it. */
function identityCheck() {
  const ids = new Set<string>()
  return (item: NamedObject) => {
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
}

function checkCurve(item: SolidNurbsCurve) {
  validateNurbsCurve(item.curve)
  if (item.offsetRegion !== undefined && !validCurveOffsetRegion(item.offsetRegion))
    throw Error('Invalid offset loop membership.')
  if (item.offsetConstruction !== undefined && !validCurveOffsetConstruction(item.offsetConstruction))
    throw Error('Invalid offset construction evidence.')
}

function checkSurface({ segmentsU, segmentsV, surface }: SolidNurbsSurface) {
  const isDivision = (n: number) => Number.isInteger(n) && n >= 2 && n <= 64
  if (!isDivision(segmentsU) || !isDivision(segmentsV)) throw new Error('Invalid NURBS display tessellation.')
  validateNurbsSurface(surface)
}

function* directDocumentValidation(
  text: string,
  instanceCache?: SolidInstanceBatchCache,
  reuseInstances?: ReusableGeometry,
): Generator<void, DirectDocument> {
  // In-memory bound only; the browser draft has its own, smaller quota (see persist in DirectModeler).
  if (text.length > MAX_DOCUMENT_CHARACTERS) throw new Error('Document exceeds 64 MB.')
  const d = JSON.parse(text) as DirectDocument
  checkDocument(d)
  const curves = (d.curves ??= []),
    surfaces = (d.surfaces ??= [])
  if (d.interchange) validateInterchange(d.interchange)
  if (!Array.isArray(curves) || !Array.isArray(surfaces) || curves.length + surfaces.length > 128)
    throw new Error('Invalid Solid NURBS collection.')
  validateDirectGroups(d.groups)
  const checkIdentity = identityCheck()
  for (const items of [d.sketches, d.bodies, curves, surfaces]) for (const item of items) checkIdentity(item)
  for (const source of d.sourceBodies ?? []) {
    checkIdentity(source)
    qualifySourceBodyRecord(source)
    yield
  }
  for (const sketch of d.sketches) {
    validateSketch(sketch)
    yield
  }
  d.sketches = pruneSketchCurveConstraints(d.sketches)
  for (const sketch of d.sketches) validateSketchCurveConstraints(sketch, d.sketches)
  for (const body of d.bodies) {
    validateBody(body)
    yield
  }
  // Validate serialized caches first, then derive linked geometry from validated sources.
  const attachReused = resolveLinkedBodies(d, instanceCache, reuseInstances)
  for (const curve of curves) {
    checkCurve(curve)
    yield
  }
  for (const surface of surfaces) {
    checkSurface(surface)
    yield
  }
  if (d.cplane !== undefined && !validCPlane(d.cplane)) throw Error('Invalid construction plane.')
  const objects: { id: string }[] = [...d.sketches, ...d.bodies, ...curves, ...surfaces, ...(d.sourceBodies ?? [])]
  const pivots = validatePivots(d.pivots, new Set(objects.map(object => object.id)))
  if (pivots) d.pivots = pivots
  else delete d.pivots
  // JSON.parse and newly sampled sketch points already have exclusive ownership.
  // Preserve JSON number normalization without serializing/copying the whole tree.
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
  reuseInstances?: ReusableGeometry,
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
