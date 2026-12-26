import type { Vec3 } from '../kernel/geometry/math3d'
import { transformSelection } from './directSolidTools'
import { parseDirectDocument, serializeDirectDocument, type DirectBody, type DirectDocument } from './directModeling'
import type { SolidNurbsCurve, SolidNurbsSurface } from '../kernel/solidNurbs'
import { documentUnit, isDocumentLengthUnit, toMillimetres, type DocumentLengthUnit } from './documentUnits'

/**
 * Copy with a base point between documents (roadmap C6). The clipboard carries a versioned
 * JSON payload: the copied bodies and sketches in kernel millimetres, the base point in the
 * source document's units and that unit. Pasting maps the base point onto a target point given
 * in the target document's units, so the geometry keeps its physical size across documents
 * with different units. Solid NURBS curves and surfaces travel too: their control points are
 * Cartesian with separate weights, so the paste offset is an exact control-point translation.
 */
export const DIRECT_CLIPBOARD_FORMAT = 'open-scad-viewer/direct-objects'
export const DIRECT_CLIPBOARD_VERSION = 1
export const MAX_DIRECT_CLIPBOARD_CHARACTERS = 32 * 1024 * 1024

export interface DirectClipboardPayload {
  format: typeof DIRECT_CLIPBOARD_FORMAT
  version: typeof DIRECT_CLIPBOARD_VERSION
  units: DocumentLengthUnit
  basePoint: Vec3
  sketches: DirectDocument['sketches']
  bodies: DirectDocument['bodies']
  /** Optional so payloads written before NURBS support still parse. */
  curves?: SolidNurbsCurve[]
  surfaces?: SolidNurbsSurface[]
}

const finiteVec3 = (value: unknown): value is Vec3 =>
  Array.isArray(value) && value.length === 3 && value.every(v => typeof v === 'number' && Number.isFinite(v))

export function createDirectClipboardPayload(
  document: DirectDocument,
  ids: readonly string[],
  basePoint: Vec3,
): string {
  if (!finiteVec3(basePoint)) throw Error('The base point must be three finite numbers.')
  const selected = new Set(ids)
  const sketches = document.sketches.filter(s => selected.has(s.id))
  // Linked instances need their source; copy them as independent bodies only when the source comes along.
  const bodies = document.bodies.filter(b => selected.has(b.id) && (!b.instance || selected.has(b.instance.sourceId)))
  // Group membership belongs to the source document; a bridge keeps its link only when both sources come along.
  const curves = (document.curves ?? [])
    .filter(c => selected.has(c.id))
    .map(({ group: _group, ...c }) =>
      c.bridge && !(selected.has(c.bridge.sourceA) && selected.has(c.bridge.sourceB)) ? { ...c, bridge: undefined } : c,
    )
    .map(c => JSON.parse(JSON.stringify(c)) as SolidNurbsCurve)
  const surfaces = (document.surfaces ?? [])
    .filter(s => selected.has(s.id))
    .map(({ group: _group, ...s }) => structuredClone(s))
  if (!sketches.length && !bodies.length && !curves.length && !surfaces.length)
    throw Error('Select bodies, sketches, curves or surfaces to copy.')
  const payload: DirectClipboardPayload = {
    format: DIRECT_CLIPBOARD_FORMAT,
    version: DIRECT_CLIPBOARD_VERSION,
    units: documentUnit(document),
    basePoint: [...basePoint] as Vec3,
    sketches: [],
    bodies: [],
  }
  // Serialize through the document writer so meshes become plain JSON arrays.
  const objects = JSON.parse(serializeDirectDocument({ version: 1, sketches, bodies }))
  payload.sketches = objects.sketches
  payload.bodies = objects.bodies
  if (curves.length) payload.curves = curves
  if (surfaces.length) payload.surfaces = surfaces
  const text = JSON.stringify(payload)
  if (text.length > MAX_DIRECT_CLIPBOARD_CHARACTERS) throw Error('The selection is too large to copy.')
  return text
}

/** Validates the envelope; the objects themselves are validated when pasted into a document. */
export function parseDirectClipboardPayload(text: string): DirectClipboardPayload {
  if (typeof text !== 'string' || text.length > MAX_DIRECT_CLIPBOARD_CHARACTERS)
    throw Error('Clipboard data is too large.')
  let value: Partial<DirectClipboardPayload>
  try {
    value = JSON.parse(text) as Partial<DirectClipboardPayload>
  } catch {
    throw Error('The clipboard does not contain copied objects.')
  }
  if (!value || value.format !== DIRECT_CLIPBOARD_FORMAT) throw Error('The clipboard does not contain copied objects.')
  if (value.version !== DIRECT_CLIPBOARD_VERSION) throw Error('Copied objects come from an unsupported version.')
  if (
    !isDocumentLengthUnit(value.units) ||
    !finiteVec3(value.basePoint) ||
    !Array.isArray(value.sketches) ||
    !Array.isArray(value.bodies) ||
    (value.curves !== undefined && !Array.isArray(value.curves)) ||
    (value.surfaces !== undefined && !Array.isArray(value.surfaces))
  )
    throw Error('Copied objects are malformed.')
  if (!value.sketches.length && !value.bodies.length && !value.curves?.length && !value.surfaces?.length)
    throw Error('Copied objects are malformed.')
  return value as DirectClipboardPayload
}

/**
 * Paste into `target` with fresh ids so that the copied base point lands on `targetPoint`
 * (in the target document's units). Returns the new document, for the parser to validate, and the created ids.
 */
export function pasteDirectClipboardPayload(
  target: DirectDocument,
  payload: DirectClipboardPayload,
  targetPoint: Vec3,
  newId: () => string = () => crypto.randomUUID(),
): { document: DirectDocument; ids: string[] } {
  const paste = preparePaste(target, payload, targetPoint, newId)
  if (!paste.move) return { document: paste.document, ids: paste.ids }
  const { objects, ids, delta } = paste.move
  const placed = transformSelection(parseDirectDocument(serializeDirectDocument(objects)), ids, delta, [0, 0, 1], 0, 1)
  return { document: paste.finish(placed), ids: paste.ids }
}

export interface PreparedPaste {
  /** The pasted objects where they were copied. */
  document: DirectDocument
  ids: string[]
  /** The sketches and independent bodies that must move, as a document of their own; absent when nothing moves. */
  move?: { objects: DirectDocument; ids: string[]; delta: Vec3 }
  /** The final document from the moved objects. Linked copies follow without their geometry. */
  finish: (placed: DirectDocument) => DirectDocument
}

/** Everything of a paste but the move of the objects, which the caller may leave to a worker. */
export function preparePaste(
  target: DirectDocument,
  payload: DirectClipboardPayload,
  targetPoint: Vec3,
  newId: () => string = () => crypto.randomUUID(),
): PreparedPaste {
  if (!finiteVec3(targetPoint)) throw Error('The target point must be three finite numbers.')
  const baseMm = payload.basePoint.map(v => toMillimetres(v, payload.units)) as Vec3
  const targetMm = targetPoint.map(v => toMillimetres(v, documentUnit(target))) as Vec3
  const delta = [0, 1, 2].map(k => targetMm[k]! - baseMm[k]!) as Vec3
  const taken = new Set(
    [
      ...target.sketches,
      ...target.bodies,
      ...(target.curves ?? []),
      ...(target.surfaces ?? []),
      ...(target.sourceBodies ?? []),
    ].map(o => o.id),
  )
  const ids = new Map<string, string>()
  const payloadCurves = payload.curves ?? [],
    payloadSurfaces = payload.surfaces ?? []
  for (const object of [...payload.sketches, ...payload.bodies, ...payloadCurves, ...payloadSurfaces]) {
    let id = newId()
    while (taken.has(id)) id = newId()
    taken.add(id)
    ids.set(object.id, id)
  }
  // Fresh containers over the payload's own geometry, which nothing changes in place.
  const sketches = payload.sketches.map(s => ({ ...s, id: ids.get(s.id)! }))
  const bodies = payload.bodies.map(b => {
    const body = { ...b, id: ids.get(b.id)! }
    if (body.instance)
      body.instance = { ...body.instance, sourceId: ids.get(body.instance.sourceId) ?? body.instance.sourceId }
    return body
  })
  const shift = (p: number[]) => p.map((v, k) => v + (delta[k] ?? 0))
  const curves = structuredClone(payloadCurves).map(c => {
    const curve = { ...c, id: ids.get(c.id)!, curve: { ...c.curve, controlPoints: c.curve.controlPoints.map(shift) } }
    if (curve.bridge)
      curve.bridge = {
        ...curve.bridge,
        sourceA: ids.get(curve.bridge.sourceA)!,
        sourceB: ids.get(curve.bridge.sourceB)!,
      }
    return curve
  })
  const surfaces = structuredClone(payloadSurfaces).map(s => ({
    ...s,
    id: ids.get(s.id)!,
    surface: { ...s.surface, controlPoints: s.surface.controlPoints.map(row => row.map(shift)) },
  }))
  const joined: DirectDocument = {
    ...target,
    sketches: [...target.sketches, ...sketches],
    bodies: [...target.bodies, ...bodies],
    curves: [...(target.curves ?? []), ...curves],
    surfaces: [...(target.surfaces ?? []), ...surfaces],
  }
  const created = [...ids.values()]
  const moved = [...sketches, ...bodies.filter(body => !body.instance)].map(o => o.id)
  // The commit validates the result; only a move needs the pasted objects resolved here.
  if (!(sketches.length + bodies.length) || delta.every(v => v === 0))
    return { document: joined, ids: created, finish: () => joined }
  const independent = bodies.filter(body => !body.instance)
  const finish = (placed: DirectDocument): DirectDocument => {
    const placedBodies = new Map(placed.bodies.map(body => [body.id, body]))
    // A linked copy moves together with its source, so only the frame between them changes.
    // Its geometry is resolved when the paste is committed.
    const follow = (body: DirectBody): DirectBody => {
      const { sourceId, matrix } = body.instance!
      const follows = placedBodies.has(sourceId)
      const moveRow = (row: number[], k: number) => {
        const turned = follows ? row[0]! * delta[0] + row[1]! * delta[1] + row[2]! * delta[2] : 0
        return [row[0]!, row[1]!, row[2]!, row[3]! + delta[k]! - turned]
      }
      return { ...body, instance: { sourceId, matrix: [...matrix.slice(0, 3).map(moveRow), matrix[3]!] } }
    }
    return {
      ...joined,
      sketches: [...target.sketches, ...placed.sketches],
      bodies: [...target.bodies, ...bodies.map(body => placedBodies.get(body.id) ?? follow(body))],
    }
  }
  const objects: DirectDocument = { version: 1, sketches, bodies: independent }
  // Only linked copies were pasted: there is nothing to resolve.
  if (!moved.length) return { document: finish(objects), ids: created, finish }
  return { document: joined, ids: created, move: { objects, ids: moved, delta }, finish }
}
