import { validRepairMesh } from './manifoldRepair'
import type { SurfaceBodyPreview } from '../../surfaceBodyPreview'
import type { NurbsCurve } from '../../nurbsCurve'
import type { NurbsSurface } from '../../nurbsSurface'
import type { NurbsBrep } from '../../geometry/brep/core'
import type { GraphOperation, FullRoundExchange } from '../../retainedCad'
import { isObjectRecord, isNonnegativeFinite } from './predicates'

const index = (i: number, array: unknown[]) => Number.isSafeInteger(i) && i >= 0 && i < array.length
const vector = (a: number[], dim: number) => Array.isArray(a) && a.length === dim && a.every(Number.isFinite)
const weights = (w: number[], n: number) => vector(w, n) && w.every(x => x > 0)
function axis(degree: number, knots: number[], count: number) {
  return (
    Number.isInteger(degree) &&
    degree > 0 &&
    degree <= 25 &&
    count > degree &&
    count <= 256 &&
    vector(knots, count + degree + 1) &&
    knots[degree]! < knots[count]! &&
    knots.every((k, i) => !i || k >= knots[i - 1]!)
  )
}
function curve(c: NurbsCurve, dim: number) {
  const p = c?.controlPoints
  return (
    Array.isArray(p) &&
    axis(c.degree, c.knots, p.length) &&
    weights(c.weights, p.length) &&
    p.every(x => vector(x, dim))
  )
}
function surface(s: NurbsSurface) {
  const p = s?.controlPoints
  if (!Array.isArray(p) || !Array.isArray(p[0])) return false
  const n = p[0].length
  return (
    axis(s.degreeU, s.knotsU, p.length) &&
    axis(s.degreeV, s.knotsV, n) &&
    Array.isArray(s.weights) &&
    s.weights.length === p.length &&
    p.every(
      (row, i) => Array.isArray(row) && row.length === n && weights(s.weights[i]!, n) && row.every(x => vector(x, 3)),
    )
  )
}

const keys = ['bodies', 'shells', 'faces', 'loops', 'edges', 'vertices'] as const

/** Check the wire shape and references before exposing a worker result. Only native replay certifies geometry. */
export function closedModel(value: unknown, allowEmpty = false): value is NurbsBrep {
  if (!isObjectRecord(value)) return false
  const m = value as unknown as NurbsBrep
  if (!Number.isFinite(m.toleranceMm) || m.toleranceMm <= 0) return false
  if (keys.some(k => !Array.isArray(m[k]) || m[k].length > 1_048_576)) return false
  if (!m.bodies.length) return allowEmpty && keys.every(k => !m[k].length)
  if (
    keys.some(k => {
      const ids = m.topologyIds?.[k]
      return (
        !m[k].length ||
        !Array.isArray(ids) ||
        ids.length !== m[k].length ||
        ids.some(id => typeof id !== 'string' || !id.length) ||
        new Set(ids).size !== ids.length
      )
    })
  )
    return false
  return (
    m.vertices.every(v => vector(v?.point, 3)) &&
    m.edges.every(e => vector(e?.vertices, 2) && e.vertices.every(i => index(i, m.vertices)) && curve(e.curve, 3)) &&
    m.loops.every(
      l =>
        Array.isArray(l?.coedges) &&
        l.coedges.length > 0 &&
        l.coedges.every(c => index(c?.edge, m.edges) && typeof c.reversed === 'boolean' && curve(c.pcurve, 2)),
    ) &&
    m.faces.every(
      f =>
        index(f?.outer, m.loops) &&
        Array.isArray(f.holes) &&
        f.holes.every(i => index(i, m.loops)) &&
        surface(f.surface),
    ) &&
    m.shells.every(
      s =>
        s?.closed === true &&
        Array.isArray(s.faces) &&
        s.faces.length > 0 &&
        s.faces.every(f => index(f?.face, m.faces) && typeof f.reversed === 'boolean'),
    ) &&
    m.bodies.every(
      b =>
        index(b?.outerShell, m.shells) &&
        Array.isArray(b.innerShells) &&
        b.innerShells.every(i => index(i, m.shells) && i !== b.outerShell),
    )
  )
}
export function validGraphSnapshot(v: unknown, operation: GraphOperation) {
  return (
    isObjectRecord(v) &&
    v.format === 'brep-graph-boolean/1' &&
    v.operation === operation &&
    ['union', 'intersection', 'difference', 'xor'].includes(operation) &&
    closedModel(v.first) &&
    closedModel(v.second) &&
    closedModel(v.model, operation !== 'union')
  )
}
export function validFullRoundExchange(v: unknown, cursor: number): v is FullRoundExchange {
  return (
    isObjectRecord(v) &&
    v.cursor === cursor &&
    Number.isSafeInteger(cursor) &&
    cursor >= 0 &&
    cursor < 32 &&
    v.sourceRepresentation === 'rational-brep' &&
    v.representation === 'binary64-brep' &&
    v.permitsTopologyChange === false &&
    closedModel(v.model) &&
    v.model.bodies.length === 1 &&
    isNonnegativeFinite(v.supportErrorUpperMm) &&
    v.supportErrorUpperMm <= v.model.toleranceMm / 4
  )
}
export function validStepExport(v: unknown, scope: 'assembly' | 'body' | 'curves' | 'surfaces') {
  if (!isObjectRecord(v) || typeof v.text !== 'string') return false
  const t = v.text
  return (
    t.startsWith('ISO-10303-21;') &&
    t.trimEnd().endsWith('END-ISO-10303-21;') &&
    t.includes('FILE_SCHEMA((') &&
    t.includes('DATA;') &&
    t.includes('=PRODUCT_DEFINITION(') &&
    (scope === 'body' ||
      (scope === 'assembly' && t.includes('=NEXT_ASSEMBLY_USAGE_OCCURRENCE(')) ||
      (scope === 'curves' &&
        t.includes('=GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION(') &&
        t.includes('=GEOMETRIC_CURVE_SET(')) ||
      (scope === 'surfaces' &&
        t.includes('=GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION(') &&
        t.includes('=RECTANGULAR_TRIMMED_SURFACE(')))
  )
}

export function previewMesh(
  preview: Pick<SurfaceBodyPreview, 'lines' | 'mesh'>,
  model: NurbsBrep | null,
  maxPoints = 25,
) {
  const { mesh, lines } = preview
  if (!Array.isArray(lines)) return false
  if (!model?.bodies.length) return mesh === null && !lines.length
  return (
    validRepairMesh(mesh) &&
    lines.length > 0 &&
    lines.length <= 8192 &&
    lines.length === model.edges.filter(e => !e.degenerate).length &&
    lines.every(l => Array.isArray(l) && l.length >= 2 && l.length <= maxPoints && l.every(p => vector(p, 3)))
  )
}

export function validSurfaceBody(value: unknown, operation: GraphOperation | 1 | -1, tolerance: number) {
  if (!isObjectRecord(value)) return false
  const preview = value as unknown as SurfaceBodyPreview
  if (typeof operation === 'string')
    return (
      preview.type === 'graph' &&
      validGraphSnapshot(preview.snapshot, operation) &&
      previewMesh(preview, preview.snapshot.model)
    )
  if (preview.type !== 'patch' || !isObjectRecord(preview.skin)) return false
  const { skin } = preview
  if (skin.model === null) {
    return (
      skin.solidGeometryCertified === false &&
      [
        'NormalOffsetUnresolved',
        'NormalOffsetExceedsTolerance',
        'RegularityUnresolved',
        'SourceDegenerate',
        'OffsetDegeneracy',
        'AgreementUnresolved',
        'VolumeOrientationMismatch',
        'VolumeEmbeddingUnresolved',
      ].includes(skin.stop) &&
      previewMesh(preview, null)
    )
  }
  return (
    skin.stop === 'ConstructedCertifiedSolid' &&
    skin.solidGeometryCertified === true &&
    skin.roundingInclusiveThicknessCertified === true &&
    skin.agreementComplete === true &&
    isNonnegativeFinite(skin.continuousThicknessErrorUpperMm) &&
    skin.continuousThicknessErrorUpperMm <= tolerance &&
    skin.volumeEmbedding?.orientation === operation &&
    skin.volumeEmbedding.unresolvedCell === null &&
    [skin.normalCells, skin.regularityCells, skin.agreementCells, skin.volumeEmbedding.cells].every(
      n => Number.isSafeInteger(n) && n > 0 && n <= 100000,
    ) &&
    closedModel(skin.model) &&
    skin.model.faces.length === 6 &&
    skin.model.edges.length === 12 &&
    skin.model.vertices.length === 8 &&
    skin.model.shells.length === 1 &&
    skin.model.bodies.length === 1 &&
    previewMesh(preview, skin.model)
  )
}

/** Native knot and periodicity validation runs again in parseDirectDocument.
 * Cross-check the family, aggregate counts and active parameter intervals
 * before accepting the worker payload as editable NURBS. */
export function validSplineImport(value: unknown, family: 'curves' | 'surfaces'): boolean {
  if (!isObjectRecord(value)) return false
  const { geometry, report, basisWindows } = value as unknown as import('../../cadStepSplines').StepSplineImport
  if (
    geometry?.kind !== family ||
    (report?.protocol !== 'AP242' && report?.protocol !== 'AP214' && report?.protocol !== 'AP203') ||
    report.kind !== family ||
    report.solid !== false ||
    !Number.isFinite(report.mmPerUnit) ||
    report.mmPerUnit <= 0 ||
    (report.uncertaintyMm !== null && (!Number.isFinite(report.uncertaintyMm) || report.uncertaintyMm <= 0)) ||
    !Number.isInteger(report.count) ||
    report.count < 1 ||
    report.count > 256 ||
    !Number.isInteger(report.controlPoints) ||
    report.controlPoints < 2 ||
    report.controlPoints > 60000 ||
    !Array.isArray(basisWindows)
  )
    return false
  let total = 0
  if (geometry.kind === 'curves') {
    if (!Array.isArray(geometry.curves) || geometry.curves.length !== report.count || basisWindows.length) return false
    for (const c of geometry.curves) {
      if (!curve(c, 3) || typeof c.periodic !== 'boolean') return false
      total += c.controlPoints.length
    }
  } else {
    if (
      !Array.isArray(geometry.surfaces) ||
      geometry.surfaces.length !== report.count ||
      basisWindows.length !== report.count
    )
      return false
    for (const [i, s] of geometry.surfaces.entries()) {
      const b = basisWindows[i]
      if (!surface(s) || typeof s.periodicU !== 'boolean' || typeof s.periodicV !== 'boolean' || !b || !vector(b, 4))
        return false
      const m = s.controlPoints.length,
        n = s.controlPoints[0]!.length
      if (
        s.knotsU[s.degreeU] !== Math.min(b[0], b[1]) ||
        s.knotsU[m] !== Math.max(b[0], b[1]) ||
        s.knotsV[s.degreeV] !== Math.min(b[2], b[3]) ||
        s.knotsV[n] !== Math.max(b[2], b[3])
      )
        return false
      total += m * n
      if (total > report.controlPoints) return false
    }
  }
  return total === report.controlPoints
}
