import type { StepDimension, StepPmiRequest, StepPmiModel, StepTolerance } from '../../cadStepPmi'
import { isObjectRecord } from './predicates'

const entity = (id: number) => Number.isSafeInteger(id) && id > 0
const point = (p: number[]) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)
const strings = (list: string[]) => Array.isArray(list) && list.every(x => typeof x === 'string')
const validFaces = (ids: string[], faces: Set<string>) => strings(ids) && ids.every(id => faces.has(id))
const limit = (x: number | null) => x === null || Number.isFinite(x)
const validDimension = (d: StepDimension, faces: Set<string>) =>
  isObjectRecord(d) &&
  entity(d.entity) &&
  typeof d.name === 'string' &&
  (d.unit === 'mm' || d.unit === 'deg') &&
  limit(d.nominal) &&
  (d.nominal !== null || d.lower !== null) &&
  strings(d.notes) &&
  limit(d.lower) &&
  limit(d.upper) &&
  (d.lower === null) === (d.upper === null) &&
  (d.fit === null || typeof d.fit === 'string') &&
  validFaces(d.faceIds, faces) &&
  (d.toFaceIds === null || validFaces(d.toFaceIds, faces))

function validTolerance(t: StepTolerance, faces: Set<string>, data: StepPmiModel) {
  return (
    isObjectRecord(t) &&
    entity(t.entity) &&
    entity(t.shapeAspect) &&
    faces.has(t.faceId) &&
    (t.faceIds
      ? validFaces(t.faceIds, faces) && t.faceIds[0] === t.faceId
      : data.shapeAspectToFace[t.shapeAspect] === t.faceId) &&
    Number.isFinite(t.magnitude) &&
    t.magnitude >= 0 &&
    typeof t.name === 'string' &&
    typeof t.kind === 'string' &&
    t.kind.endsWith('_TOLERANCE') &&
    strings(t.modifiers) &&
    Array.isArray(t.datumReferences) &&
    t.datumReferences.every(
      r =>
        isObjectRecord(r) &&
        strings(r.modifiers) &&
        typeof r.precedence === 'string' &&
        Array.isArray(r.datums) &&
        r.datums.length > 0 &&
        r.datums.every(
          d =>
            isObjectRecord(d) &&
            entity(d.entity) &&
            entity(d.featureEntity) &&
            typeof d.label === 'string' &&
            strings(d.modifiers) &&
            (d.faceId === null ? d.faceIds?.length === 0 : faces.has(d.faceId)),
        ),
    )
  )
}

const validAspect = (a: StepPmiModel['shapeAspects'][number], faces: Set<string>) =>
  isObjectRecord(a) &&
  entity(a.entity) &&
  typeof a.name === 'string' &&
  strings(a.candidateFaceIds) &&
  a.candidateFaceIds.every(id => faces.has(id)) &&
  (a.attributes === undefined ||
    (Array.isArray(a.attributes) &&
      a.attributes.every(
        row =>
          isObjectRecord(row) &&
          typeof row.name === 'string' &&
          (row.kind === 'text'
            ? typeof row.value === 'string'
            : (row.kind === 'number' || row.kind === 'lengthMm') && Number.isFinite(row.value)),
      )))

function matches(request: StepPmiRequest, data: StepPmiModel) {
  if (request.action === 'read') return true
  if (request.action === 'presentation') {
    const anchors = new Map(request.layouts.map(l => [l.entity, l.anchorMm]))
    for (const line of data.presentationPolylines) {
      if (!line.semanticEntity) continue
      const anchor = anchors.get(line.semanticEntity)
      if (anchor && line.points.some(p => anchor.every((x, i) => p[i] === x))) anchors.delete(line.semanticEntity)
    }
    return anchors.size === 0
  }
  if (request.action === 'dimension') {
    const added = (data.dimensions ?? []).slice(-request.dimensions.length)
    return (
      added.length === request.dimensions.length &&
      request.dimensions.every((input, i) => {
        const row = added[i]!
        return (
          row.nominal !== null &&
          row.unit === (input.kind === 'angle' ? 'deg' : 'mm') &&
          row.faceIds.length === 1 &&
          row.faceIds[0] === input.faceId &&
          (row.toFaceIds?.[0] ?? null) === input.toFaceId &&
          (row.lower === null) === (input.deviations === null)
        )
      })
    )
  }
  const tail = data.tolerances.slice(-request.tolerances.length)
  return request.tolerances.every((input, i) => {
    const t = tail[i]
    return (
      t?.kind === input.kind &&
      t.name === input.name &&
      t.magnitude === input.magnitudeMm &&
      t.faceId === input.faceId &&
      t.datumReferences.length === input.datums.length &&
      input.datums.every((d, j) => {
        const ds = t.datumReferences[j]?.datums
        return ds?.length === 1 && ds[0]!.label === d.label && ds[0]!.faceId === d.faceId
      })
    )
  })
}

/** The original graph must still surround one inserted block. This checks
 * the worker reply structure, not semantic or dimensional conformance. */
function inserted(src: string, out: string | null) {
  if (typeof out !== 'string' || out.length <= src.length || out.length > 16 * 1024 * 1024) return false
  let i = 0
  while (i < src.length && src[i] === out[i]) i++
  return out.endsWith(src.slice(i)) && /ENDSEC\s*;/i.test(src.slice(i))
}

export function validPmiResult(request: StepPmiRequest, raw: unknown) {
  if (!isObjectRecord(raw) || !isObjectRecord(raw.report)) return false
  const { text, mesh, report: r } = raw as unknown as import('../../stepPmiDrawing').StepPmiReply
  const reading = request.action === 'read'
  if (reading ? text !== null : !inserted(request.text, text)) return false
  if (
    r.schema !== 'step-bound-pmi/1' ||
    r.units !== 'mm' ||
    r.permitsTopologyChange !== false ||
    !/^[0-9a-f]{64}$/.test(r.graphIdentity) ||
    !strings(r.faceIds) ||
    !r.faceIds.every(f => /^f:[0-9a-f]{32}$/.test(f))
  )
    return false
  const faces = new Set(r.faceIds)
  if (faces.size !== r.faceIds.length) return false
  if (
    mesh !== undefined &&
    (!reading ||
      !isObjectRecord(mesh) ||
      !Array.isArray(mesh.positions) ||
      !Array.isArray(mesh.indices) ||
      !Array.isArray(mesh.owners) ||
      mesh.positions.length % 3 !== 0 ||
      !mesh.positions.every(Number.isFinite) ||
      !mesh.indices.every(i => Number.isSafeInteger(i) && i >= 0 && i < mesh.positions.length / 3) ||
      mesh.owners.length * 3 !== mesh.indices.length ||
      mesh.owners.length > 6000 ||
      !mesh.owners.every(i => Number.isSafeInteger(i) && i >= 0 && i < r.faceIds.length))
  )
    return false
  const data = r.pmi
  if (data === null)
    return (
      reading && r.status === 'unresolved' && typeof r.error?.kind === 'string' && typeof r.error.message === 'string'
    )
  if (
    r.error !== null ||
    !isObjectRecord(data) ||
    data.schema !== 'open-scad-viewer.step-pmi.v1' ||
    data.capability !== 'step-ap242-semantic-pmi/1' ||
    !isObjectRecord(data.shapeAspectToFace) ||
    !Object.values(data.shapeAspectToFace).every(id => faces.has(id)) ||
    !Array.isArray(data.shapeAspects) ||
    !Array.isArray(data.shapeAspectRelationships) ||
    !Array.isArray(data.datumFeatures) ||
    !Array.isArray(data.tolerances) ||
    !Array.isArray(data.presentationPolylines) ||
    !Array.isArray(data.diagnostics)
  )
    return false
  const dimensions = data.dimensions ?? []
  if (!Array.isArray(dimensions) || !dimensions.every(d => validDimension(d, faces))) return false
  const semantic = data.datumFeatures.length + data.tolerances.length + dimensions.length > 0
  if (
    (r.status === 'semantic') !== semantic ||
    !['semantic', 'empty', 'unresolved', 'presentation-only'].includes(r.status)
  )
    return false
  return (
    data.diagnostics.every(n => isObjectRecord(n) && typeof n.kind === 'string' && typeof n.message === 'string') &&
    data.datumFeatures.every(
      d =>
        isObjectRecord(d) &&
        entity(d.entity) &&
        typeof d.label === 'string' &&
        faces.has(d.faceId) &&
        (d.faceIds === undefined || validFaces(d.faceIds, faces)),
    ) &&
    data.shapeAspects.every(a => validAspect(a, faces)) &&
    data.tolerances.every(t => validTolerance(t, faces, data)) &&
    data.presentationPolylines.every(
      l =>
        isObjectRecord(l) &&
        entity(l.sourceEntity) &&
        (l.semanticEntity === null || entity(l.semanticEntity)) &&
        Array.isArray(l.points) &&
        l.points.length > 1 &&
        l.points.every(point),
    ) &&
    matches(request, data)
  )
}
