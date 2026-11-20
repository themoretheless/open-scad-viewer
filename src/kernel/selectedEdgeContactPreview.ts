import type { NurbsBrep } from './geometry/brep/core'
import { callGeometryRust } from './geometry/kernel'
import { evaluateNurbsCurvePoints, type NurbsCurve } from './nurbsCurve'
import type { NurbsSurface } from './nurbsSurface'

export interface ContactSelection {
  edgeId: string
  shellId: string
  radiusMm: number
}
export interface SelectedContactRequest extends ContactSelection {
  model: NurbsBrep
  keepUv?: [[number, number], [number, number]]
  sides: [number, number]
  domains: [[number, number, number, number], [number, number, number, number]]
}
export interface ContactPreview extends ContactSelection {
  surface: NurbsSurface
  contacts: {
    supportFaceId: string
    reversed: boolean
    curve: NurbsCurve
    supportPcurve: NurbsCurve
    skinPcurve: NurbsCurve
  }[]
  retention: null | {
    endNormals: {
      vertexId: string
      decision: 'expandEndRegion' | 'unresolved' | 'noNormalObstructionProven'
      normalGapLower: number | null
      minimumSeams: number | null
    }[]
    maximumChainNormalError: number
    rootVertexIds: string[]
    regions: {
      sourceFaceId: string
      retainedFaceIds: string[]
      replacementFaceIds: string[]
      cuts: { edgeId: string; curve: NurbsCurve }[]
    }[]
  }
  displayLines: number[][][]
  rootParameters: [number, number][]
  rootErrorUpperMm: number[]
  applicationAdmitted: false
}
export function contactExpectation(request: SelectedContactRequest) {
  const { edgeId, shellId, radiusMm, model } = request
  const ids = model.topologyIds
  const edge = ids?.edges.findIndex(id => id === edgeId) ?? -1
  const shell = ids?.shells.findIndex(id => id === shellId) ?? -1
  const supports =
    model.shells[shell]?.faces.flatMap(({ face }) => {
      const f = model.faces[face]!
      return [f.outer, ...f.holes].some(i => model.loops[i]!.coedges.some(c => c.edge === edge))
        ? [ids!.faces[face]]
        : []
    }) ?? []
  return { edgeId, shellId, radiusMm, supports, trim: !!request.keepUv, tolerance: model.toleranceMm }
}

export function validContactPreview(value: unknown, e: ReturnType<typeof contactExpectation>): value is ContactPreview {
  const r = value as ContactPreview
  const pair = (x: unknown): x is [number, number] => Array.isArray(x) && x.length === 2 && x.every(Number.isFinite)
  const spline = (c: NurbsCurve, dimension: number) =>
    c &&
    Number.isSafeInteger(c.degree) &&
    c.degree >= 1 &&
    Array.isArray(c.controlPoints) &&
    c.controlPoints.length > c.degree &&
    c.controlPoints.every(p => Array.isArray(p) && p.length === dimension && p.every(Number.isFinite)) &&
    c.weights?.length === c.controlPoints.length &&
    c.weights.every(w => Number.isFinite(w) && w > 0) &&
    c.knots?.length === c.weights.length + c.degree + 1 &&
    c.knots.every((k, i) => Number.isFinite(k) && (!i || k >= c.knots[i - 1]!))
  const s = r?.surface
  return (
    !!s &&
    r.applicationAdmitted === false &&
    r.edgeId === e.edgeId &&
    r.shellId === e.shellId &&
    r.radiusMm === e.radiusMm &&
    r.radiusMm > 0 &&
    Array.isArray(r.rootParameters) &&
    r.rootParameters.length === 2 &&
    r.rootParameters.every(p => pair(p) && p[0] <= p[1]) &&
    r.rootParameters[0]![1] < r.rootParameters[1]![0] &&
    pair(r.rootErrorUpperMm) &&
    r.rootErrorUpperMm.every(v => v >= 0 && v <= e.tolerance) &&
    Array.isArray(r.displayLines) &&
    (e.trim
      ? !!r.retention &&
        r.retention.rootVertexIds?.length === 2 &&
        new Set(r.retention.rootVertexIds).size === 2 &&
        r.retention.rootVertexIds.every(id => /^v:[0-9a-f]{32}$/.test(id)) &&
        Number.isFinite(r.retention.maximumChainNormalError) &&
        r.retention.maximumChainNormalError > 0 &&
        Array.isArray(r.retention.endNormals) &&
        r.retention.endNormals.length === 2 &&
        r.retention.endNormals.every((end, i) => {
          const retention = r.retention!
          if (end?.vertexId !== retention.rootVertexIds[i]) return false
          if (end.decision === 'unresolved') return end.normalGapLower === null && end.minimumSeams === null
          const gap = end.normalGapLower
          return (
            gap !== null &&
            Number.isFinite(gap) &&
            gap >= 0 &&
            Number.isSafeInteger(end.minimumSeams) &&
            end.minimumSeams! >= 0 &&
            end.decision === (gap > retention.maximumChainNormalError ? 'expandEndRegion' : 'noNormalObstructionProven')
          )
        }) &&
        r.retention.regions?.length === 2 &&
        new Set(r.retention.regions.map(g => g.sourceFaceId)).size === 2 &&
        r.retention.regions.every(
          g =>
            e.supports.some(id => id === g.sourceFaceId) &&
            g.retainedFaceIds.length > 0 &&
            g.replacementFaceIds.length === 1 &&
            g.cuts.length > 0 &&
            g.cuts.every(c => /^e:[0-9a-f]{32}$/.test(c.edgeId) && spline(c.curve, 3)),
        ) &&
        r.displayLines.length === r.retention.regions.reduce((n, g) => n + g.cuts.length, 0)
      : !r.retention && r.displayLines.length === 2) &&
    r.displayLines.every(
      line =>
        Array.isArray(line) &&
        line.length === 33 &&
        line.every(p => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)),
    ) &&
    e.supports.length === 2 &&
    Array.isArray(r.contacts) &&
    r.contacts.length === 2 &&
    new Set(r.contacts.map(c => c.supportFaceId)).size === 2 &&
    r.contacts.every(
      c =>
        e.supports.some(id => id === c.supportFaceId) &&
        typeof c.reversed === 'boolean' &&
        spline(c.curve, 3) &&
        spline(c.supportPcurve, 2) &&
        spline(c.skinPcurve, 2),
    ) &&
    Array.isArray(s.controlPoints) &&
    Array.isArray(s.weights) &&
    s.controlPoints.length === s.weights.length &&
    s.controlPoints.length > s.degreeU &&
    Number.isSafeInteger(s.degreeU) &&
    s.degreeU >= 1 &&
    s.knotsU?.length === s.controlPoints.length + s.degreeU + 1 &&
    s.knotsU.every((k, i) => Number.isFinite(k) && (!i || k >= s.knotsU[i - 1]!)) &&
    s.controlPoints.every((row, i) =>
      spline({ controlPoints: row, knots: s.knotsV, weights: s.weights[i]!, degree: s.degreeV }, 3),
    )
  )
}
export function previewSelectedContacts(request: SelectedContactRequest) {
  const native = callGeometryRust<Omit<ContactPreview, 'displayLines'>>('brep_selected_edge_contact_preview', {
    ...request,
  })
  const curves = native.retention?.regions.flatMap(g => g.cuts) ?? native.contacts
  const displayLines = curves.map(({ curve }) => {
    const start = curve.knots[curve.degree]!,
      end = curve.knots[curve.controlPoints.length]!
    return evaluateNurbsCurvePoints(
      curve,
      Array.from({ length: 33 }, (_, i) => start + ((end - start) * i) / 32),
    )
  })
  const value = { ...native, displayLines }
  if (!validContactPreview(value, contactExpectation(request))) throw Error('Invalid selected-edge contact preview')
  return value
}

// Convert the selected coedge's parameter window into the two ordered support charts.
export function selectedContactRequest(
  model: NurbsBrep,
  edge: number,
  radiusMm: number,
  start: number,
  end: number,
  trim = false,
): SelectedContactRequest {
  const ids = model.topologyIds,
    edgeId = ids?.edges[edge]
  if (!ids || !edgeId) throw Error('Выберите именованное ребро B-rep.')
  if (!(0 < start && start < end && end < 100)) throw Error('Начало и конец участка должны лежать между 0 и 100%.')
  for (const [index, shell] of model.shells.entries()) {
    const uses = shell.faces
      .flatMap(use => {
        const face = model.faces[use.face]!
        return [face.outer, ...face.holes].flatMap(i =>
          model.loops[i]!.coedges.filter(c => c.edge === edge).map(c => ({ use, face, c })),
        )
      })
      .sort((a, b) => a.use.face - b.use.face)
    if (!shell.closed || uses.length !== 2) continue
    const witnesses: [number, number][] = []
    const domains = uses.map(({ face, c }) => {
      const p = c.pcurve,
        surface = face.surface
      if (c.trim || p.degree !== 1 || p.controlPoints.length !== 2 || p.weights[0] !== p.weights[1])
        throw Error('Для этого предпросмотра требуется линейная параметрическая кромка.')
      const [a, b] = p.controlPoints as [[number, number], [number, number]]
      const along = a[1] === b[1] ? 0 : a[0] === b[0] ? 1 : -1
      if (along < 0) throw Error('Для этого предпросмотра выберите изопараметрическое ребро.')
      const axis = along as 0 | 1
      const first = c.reversed ? b[axis] : a[axis],
        last = c.reversed ? a[axis] : b[axis]
      const bounds = [first + ((last - first) * start) / 100, first + ((last - first) * end) / 100].sort(
        (x, y) => x - y,
      )
      const u = surface.knotsU,
        v = surface.knotsV
      if (trim) {
        const across = axis === 0 ? 1 : 0
        const limits =
          axis === 0
            ? [v[surface.degreeV]!, v[surface.controlPoints[0]!.length]!]
            : [u[surface.degreeU]!, u[surface.controlPoints.length]!]
        const far = Math.abs(a[across] - limits[0]!) > Math.abs(a[across] - limits[1]!) ? limits[0]! : limits[1]!
        const keep = a[across] + 0.75 * (far - a[across]),
          middle = (bounds[0]! + bounds[1]!) / 2
        witnesses.push(axis === 0 ? [middle, keep] : [keep, middle])
      }
      return axis === 0
        ? [...bounds, v[surface.degreeV]!, v[surface.controlPoints[0]!.length]!]
        : [u[surface.degreeU]!, u[surface.controlPoints.length]!, ...bounds]
    }) as SelectedContactRequest['domains']
    return {
      model,
      edgeId,
      shellId: ids.shells[index]!,
      radiusMm,
      domains,
      ...(trim ? { keepUv: witnesses as NonNullable<SelectedContactRequest['keepUv']> } : {}),
      sides: uses.map(x => (x.use.reversed ? 1 : -1)) as [number, number],
    }
  }
  throw Error('Требуется ребро с двумя соседними гранями в замкнутой оболочке.')
}
