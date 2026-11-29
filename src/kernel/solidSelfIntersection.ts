import { quotientExpectation, surfaceEvidence, validQuotient, type QuotientProof } from './solidQuotientProof'
export type { QuotientProof } from './solidQuotientProof'
import { brepSourceSnapshot } from './geometry/brep/sourceSnapshot'
import { axisPolarFrames, sameFrame, validPolarProofEvidence, type PolarProofEvidence } from './polarProofProtocol'
import type { NurbsBrep } from './geometry/brep'
import { callGeometryRust } from './geometry/kernel'
import {
  faceContactExpectation,
  validFaceContacts,
  type FaceContacts,
  type FaceContactLimits,
} from './solidFaceContacts'
export interface FaceInjectivity {
  polarPMatrix?: (PolarProofEvidence & { sourceSurface: NurbsBrep['faces'][number]['surface'] }) | null
  proven: boolean
  projection: [number, number] | null
  linearProjection?: [[number, number, number], [number, number, number]] | null
  projectiveProjection?: number[][] | null
  polarProjection?: number[][] | null
  contractionUpper: number | null
  spans: number
  reason:
    | 'global-polar-p-matrix'
    | 'global-projection-contraction'
    | 'global-linear-projection-contraction'
    | 'global-projective-projection-contraction'
    | 'global-polar-projection-contraction'
    | 'collapsed-boundary-requires-quotient-proof'
    | 'projection-not-proven'
    | 'work-limit'
    | 'periodic-domain'
}
export interface BoundaryAuditLimits {
  exactWork: number
  trimPairs: number
  trimCells: number
  trimDomainCells: number
}
export interface BoundaryEmbeddingEvidence {
  proven: boolean
  exactAgreement: boolean
  exactJoins: boolean
  exactWork: number
  trimValid: boolean
  positiveTrimWinding: boolean
  trimPairs: number
  trimCells: number
  trimDomainCells: number
  limits: BoundaryAuditLimits
  sourceModel: NurbsBrep
}
export interface SelfIntersection extends Omit<FaceContacts, 'scope'> {
  boundaryEmbedding?: BoundaryEmbeddingEvidence
  scope: 'within-face-and-distinct-face-pairs'
  absenceProven: boolean
  allFacesInjective: boolean
  spans: number
  maxSpans: number
  faces: Array<{ face: number; result: FaceInjectivity | null; quotientProof?: QuotientProof | null }>
}
export function faceAbsenceProven(f: SelfIntersection['faces'][number]): boolean {
  return !!(f.result?.proven || f.quotientProof?.proven)
}
export function selfIntersectionExpectation(
  model: NurbsBrep,
  toleranceUv: number,
  limits: FaceContactLimits,
  maxSpans: number,
  boundaryAudit?: BoundaryAuditLimits,
) {
  const spans = (knots: number[], degree: number, count: number) =>
    knots.slice(degree, count).filter((k, i) => k < knots[degree + i + 1]!).length
  const projectiveCandidates = callGeometryRust<number[][][][]>('cad_client_geometry', {
    operation: 'projectiveCandidates',
    surfaces: model.faces.map(f => structuredClone(f.surface)),
  })
  const collapsed = model.faces.map(({ surface: s }) => {
    const p = s.controlPoints,
      eq = (a: number[], b: number[]) => a.every((n, k) => n === b[k])
    return (
      [0, p.length - 1].some(i => {
        const knots = i === 0 ? s.knotsU.slice(0, s.degreeU + 1) : s.knotsU.slice(p.length)
        return knots.every(k => k === knots[0]) && p[i]!.every(x => eq(x, p[i]![0]!))
      }) ||
      [0, p[0]!.length - 1].some(j => {
        const knots = j === 0 ? s.knotsV.slice(0, s.degreeV + 1) : s.knotsV.slice(p[0]!.length)
        return knots.every(k => k === knots[0]) && p.every(row => eq(row[j]!, p[0]![j]!))
      })
    )
  })
  return {
    surfaces: model.faces.map(f => structuredClone(f.surface)),
    pMatrixSupported: model.faces.map(f => f.surface.degreeU <= 8 && f.surface.degreeV <= 8),
    faceEvidence: model.faces.map(f => surfaceEvidence(f.surface)),
    boundaryAudit: boundaryAudit ? { ...boundaryAudit } : undefined,
    sourceSnapshot: boundaryAudit ? brepSourceSnapshot(model) : undefined,
    ...faceContactExpectation(model, toleranceUv, limits),
    maxSpans,
    projectiveCandidates,
    collapsed,
    quotients: model.faces.map((_, i) => quotientExpectation(model, i)),
    polarCandidates: model.faces.map(({ surface }) => polarCandidates(surface)),
    faceSpans: model.faces.map(
      ({ surface: s }) =>
        spans(s.knotsU, s.degreeU, s.controlPoints.length) * spans(s.knotsV, s.degreeV, s.controlPoints[0]!.length),
    ),
  }
}
function polarCandidates(s: NurbsBrep['faces'][number]['surface']): number[][][] {
  return callGeometryRust<number[][][]>('cad_client_geometry', { operation: 'polarCandidates', surface: s })
}
const linearProjections = [
  [
    [1, 1, 0],
    [0, 0, 1],
  ],
  [
    [1, -1, 0],
    [0, 0, 1],
  ],
  [
    [1, 0, 1],
    [0, 1, 0],
  ],
  [
    [1, 0, -1],
    [0, 1, 0],
  ],
  [
    [0, 1, 1],
    [1, 0, 0],
  ],
  [
    [0, 1, -1],
    [1, 0, 0],
  ],
]
function validProvenFace(
  e: ReturnType<typeof selfIntersectionExpectation>,
  i: number,
  x: FaceInjectivity,
  nativeWitness: () => boolean,
): boolean {
  const periodic = e.domains[i]!.periodic
  const pole = e.collapsed[i]
  if (x.reason === 'global-polar-p-matrix') {
    const p = x.polarPMatrix
    if (
      periodic ||
      pole ||
      x.contractionUpper !== null ||
      x.projection !== null ||
      x.linearProjection != null ||
      x.projectiveProjection != null ||
      !validPolarProofEvidence(p) ||
      !x.polarProjection ||
      !sameFrame(p.coordinates, x.polarProjection)
    )
      return false
    const evidence = surfaceEvidence(p.sourceSurface),
      expected = e.faceEvidence[i]
    if (!evidence || !expected || evidence.length !== expected.length || !evidence.every((n, k) => n === expected[k]))
      return false
    const candidate = axisPolarFrames.findIndex(c => sameFrame(c, p.coordinates))
    if (candidate < 0 || x.spans !== e.faceSpans[i]! * (193 + 256 * (e.polarCandidates[i]!.length + candidate + 1)))
      return false
  } else {
    if (x.polarPMatrix != null) return false
    if (
      periodic ||
      pole ||
      typeof x.contractionUpper !== 'number' ||
      !Number.isFinite(x.contractionUpper) ||
      x.contractionUpper < 0 ||
      x.contractionUpper >= 1
    )
      return false
    if (x.reason !== 'global-polar-projection-contraction' && x.polarProjection != null) return false
    if (x.reason === 'global-projection-contraction') {
      if (x.projectiveProjection != null) return false
      if (
        x.spans !== e.faceSpans[i] ||
        x.linearProjection != null ||
        !Array.isArray(x.projection) ||
        x.projection.length !== 2 ||
        ![
          [0, 1],
          [0, 2],
          [1, 2],
        ].some(p => p[0] === x.projection![0] && p[1] === x.projection![1])
      )
        return false
    } else if (x.reason === 'global-linear-projection-contraction') {
      if (x.projectiveProjection != null) return false
      const basis = x.linearProjection
      if (
        x.projection !== null ||
        !Array.isArray(basis) ||
        basis.length !== 2 ||
        !basis.every(row => Array.isArray(row) && row.length === 3 && row.every(Number.isFinite))
      )
        return false
      const candidate = linearProjections.findIndex(p => p.every((row, j) => row.every((n, k) => n === basis[j]![k])))
      if ((candidate < 0 || x.spans !== e.faceSpans[i]! * (1 + 16 * (candidate + 1))) && !nativeWitness()) return false
    } else if (x.reason === 'global-projective-projection-contraction') {
      const basis = x.projectiveProjection
      if (
        x.projection !== null ||
        x.linearProjection !== null ||
        !Array.isArray(basis) ||
        basis.length !== 3 ||
        !basis.every(row => Array.isArray(row) && row.length === 4 && row.every(Number.isFinite))
      )
        return false
      const candidate = e.projectiveCandidates[i]!.findIndex(c =>
        c.every((row, j) => row.every((n, k) => n === basis[j]![k])),
      )
      if ((candidate < 0 || x.spans !== e.faceSpans[i]! * (97 + 16 * (candidate + 1))) && !nativeWitness()) return false
    } else if (x.reason === 'global-polar-projection-contraction') {
      const basis = x.polarProjection
      if (
        x.projection !== null ||
        x.linearProjection !== null ||
        x.projectiveProjection !== null ||
        !Array.isArray(basis) ||
        basis.length !== 3 ||
        !basis.every(row => Array.isArray(row) && row.length === 4 && row.every(Number.isFinite))
      )
        return false
      const candidate = e.polarCandidates[i]!.findIndex(c =>
        c.every((row, j) => row.every((n, k) => n === basis[j]![k])),
      )
      if ((candidate < 0 || x.spans !== e.faceSpans[i]! * (193 + 256 * (candidate + 1))) && !nativeWitness())
        return false
    } else return false
  }
  return true
}

export function validSelfIntersection(
  e: ReturnType<typeof selfIntersectionExpectation>,
  value: unknown,
): value is SelfIntersection {
  const r = value as SelfIntersection
  let admitted = false
  if (e.boundaryAudit) {
    const d = r?.boundaryEmbedding,
      l = e.boundaryAudit
    const work = (n: unknown, max: number) => typeof n === 'number' && Number.isSafeInteger(n) && n >= 0 && n <= max
    if (
      !d ||
      brepSourceSnapshot(d.sourceModel) !== e.sourceSnapshot ||
      !d.limits ||
      !Object.keys(l).every(k => d.limits[k as keyof BoundaryAuditLimits] === l[k as keyof BoundaryAuditLimits]) ||
      ![d.proven, d.exactAgreement, d.exactJoins, d.trimValid, d.positiveTrimWinding].every(
        n => typeof n === 'boolean',
      ) ||
      !work(d.exactWork, l.exactWork) ||
      !work(d.trimPairs, l.trimPairs) ||
      !work(d.trimCells, l.trimCells) ||
      !work(d.trimDomainCells, l.trimDomainCells)
    )
      return false
    admitted = d.exactAgreement && d.exactJoins && d.trimValid && d.positiveTrimWinding && r.allFacesInjective
    if (d.proven && (!admitted || !r.absenceProven)) return false
  } else if (r?.boundaryEmbedding !== undefined) return false
  if (
    !r ||
    r.scope !== 'within-face-and-distinct-face-pairs' ||
    r.maxSpans !== e.maxSpans ||
    !Array.isArray(r.faces) ||
    r.faces.length !== e.domains.length ||
    !validFaceContacts(e, { ...r, scope: 'distinct-face-pairs' }, admitted)
  )
    return false
  let used = 0,
    all = true
  for (let i = 0; i < r.faces.length; i++) {
    const f = r.faces[i]
    if (!f || f.face !== i) return false
    const x = f.result
    if (used === e.maxSpans) {
      if (x !== null || f.quotientProof != null) return false
      all = false
      continue
    }
    if (!x || typeof x.proven !== 'boolean' || !Number.isSafeInteger(x.spans) || x.spans < 0) return false
    const periodic = e.domains[i]!.periodic,
      pole = e.collapsed[i],
      remaining = e.maxSpans - used,
      base = periodic || pole ? 0 : Math.min(e.faceSpans[i]!, remaining)
    if (x.spans < base || x.spans > remaining) return false
    used += x.spans
    const nativeWitness = () => {
      try {
        return callGeometryRust<boolean>('cad_client_geometry', {
          operation: 'faceInjectivityWitness',
          surface: e.surfaces[i],
          maxSpans: remaining,
          report: {
            proven: x.proven,
            projection: x.projection,
            linearProjection: x.linearProjection,
            projectiveProjection: x.projectiveProjection,
            polarProjection: x.polarProjection,
            contractionUpper: x.contractionUpper,
            spans: x.spans,
            reason: x.reason,
          },
        })
      } catch {
        return false
      }
    }
    if (x.proven) {
      if (!validProvenFace(e, i, x, nativeWitness)) return false
    } else {
      if (x.polarPMatrix != null) return false
      if (
        x.projection !== null ||
        x.linearProjection != null ||
        x.projectiveProjection != null ||
        x.polarProjection != null ||
        x.contractionUpper !== null
      )
        return false
      if (periodic) {
        if (x.spans !== 0 || x.reason !== 'periodic-domain') return false
      } else if (pole) {
        if (x.spans !== 0 || x.reason !== 'collapsed-boundary-requires-quotient-proof') return false
      } else if (x.reason === 'work-limit') {
        if (x.spans !== remaining) return false
      } else if (x.reason === 'projection-not-proven') {
        const previous =
          e.faceSpans[i]! * (x.projectiveProjection !== undefined ? 193 : x.linearProjection === undefined ? 1 : 97)
        const polar =
          x.polarProjection === undefined
            ? 0
            : Math.min(
                e.polarCandidates[i]!.length,
                Math.max(0, Math.floor((remaining - previous) / (e.faceSpans[i]! * 256))),
              )
        const afterPolar = previous + polar * e.faceSpans[i]! * 256
        const pMatrix =
          x.polarPMatrix === undefined || !e.pMatrixSupported[i]
            ? 0
            : Math.min(12, Math.max(0, Math.floor((remaining - afterPolar) / (e.faceSpans[i]! * 256))))
        const expected = afterPolar + pMatrix * e.faceSpans[i]! * 256
        if (x.spans !== expected && !nativeWitness()) return false
      } else return false
    }
    if (f.quotientProof != null) {
      if (x.proven || periodic || !pole || !validQuotient(e.quotients[i]!, f.quotientProof, e.maxSpans - used))
        return false
      used += f.quotientProof.cells
    }
    all = all && faceAbsenceProven(f)
  }
  for (const pair of r.pairs) {
    const c = pair.sharedBoundary
    if (c?.kind === 'exact-hull' && c.sourceJoin) {
      const j = c.sourceJoin,
        q = e.quotients[j.blendFace]
      if (
        !q ||
        q.collapsedEnd !== j.collapsedEnd ||
        !q.sourceFrame ||
        !sameFrame(q.sourceFrame, j.sourceFrame) ||
        !r.faces[j.blendFace]!.quotientProof?.proven
      )
        return false
    }
    if (c?.kind === 'exact-hull' && c.joinedProof) {
      const j = c.joinedProof,
        q = e.quotients[j.blendFace]
      if (!q || q.collapsedEnd !== j.collapsedEnd || !r.faces[j.blendFace]!.quotientProof?.proven) return false
    }
  }
  if (e.boundaryAudit && r.boundaryEmbedding!.proven !== (admitted && r.absenceProven)) return false
  return r.spans === used && r.allFacesInjective === all && r.absenceProven === (all && r.allPairsClassified)
}
export function inspectSelfIntersection(
  model: NurbsBrep,
  toleranceUv: number,
  limits: FaceContactLimits,
  maxSpans: number,
  boundaryAudit?: BoundaryAuditLimits,
): SelfIntersection {
  return callGeometryRust<SelfIntersection>('cad_self_intersection', {
    model,
    toleranceUv,
    ...limits,
    maxSpans,
    ...(boundaryAudit ? { boundaryAudit } : {}),
  })
}
