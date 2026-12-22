import { periodicBandSourceKey, periodicStockIntersectionSourceKey } from '../periodicBand'
import { closedSsNetworkBooleanExpectation } from '../closedSsBoolean'
import { frozenGraphExpectation } from '../frozenGraphBody'

import { isNumericSequence } from '../mainSolidProtocol'
import type { MainSolidExpectation, MainSolidJob } from '../mainSolidProtocol'
import type { PolygonMesh } from '../geometry/polygon'
import { boundaryExpectation } from '../solidBoundaryAgreement'
import { callGeometryRust } from '../geometry/kernel'
import { contactQualificationExpectation } from '../nurbsOffsetContactQualification'
import { envelopeFitExpectation } from '../nurbsOffsetEnvelopeFit'
import { faceContactExpectation } from '../solidFaceContacts'
import { materialExpectation } from '../solidMaterialVolume'
import { materialWallExpectation } from '../solidMaterialWall'
import { parseBondedSolidInput } from '../bondedSolidProtocol'
import { selfIntersectionExpectation } from '../solidSelfIntersection'
import { profileBridgeChordExpectation } from '../nurbsProfileBridgeChords'
import { expressionInspectionExpectation } from '../expressionShellInspection'
import { expressionShellExpectation } from '../expressionShell'
import { solidDistanceExpectation } from '../solidDistance'
import { sourceBodyExpectation } from '../sourceBody'
import { wholeWallExpectation } from '../solidWholeWall'
import { MANIFOLD_BOOLEAN_DEFAULT_OPTIONS } from '../geometry/manifoldAnalysis'

export function arrayOf(value: unknown, length: number, check: (v: unknown) => boolean): boolean {
  if (!Array.isArray(value) || value.length !== length) return false
  for (const item of value) if (!check(item)) return false
  return true
}

export function numericSequenceOf(value: unknown, length: number, check: (v: unknown) => boolean): boolean {
  if (!isNumericSequence(value) || value.length !== length) return false
  for (let i = 0; i < length; i++) if (!check(value[i])) return false
  return true
}

export function distanceWitnessConsistent(points: number[][], bounds: number[][][], lo: number, hi: number): boolean {
  return callGeometryRust<boolean>('cad_client_geometry', {
    operation: 'distanceWitness',
    points,
    bounds,
    lo,
    hi,
    strictUpper: true,
  })
}

type JobKind = MainSolidJob['kind']
type JobOf<K extends JobKind> = MainSolidJob & { kind: K }
type ExpectationOf<K extends JobKind> = MainSolidExpectation & { kind: K }
type Builder<K extends JobKind> = (job: JobOf<K>) => ExpectationOf<K>
/** Kinds whose expectation may be the kind alone; every other kind must have a builder. */
type PlainKind = { [K in JobKind]: { kind: K } extends ExpectationOf<K> ? K : never }[JobKind]

const BUILDERS: { [K in Exclude<JobKind, PlainKind>]: Builder<K> } & { [K in PlainKind]?: Builder<K> } = {
  directHistory: job => ({ kind: job.kind, request: structuredClone(job.request) }),
  retainedFeature: job => ({
    kind: job.kind,
    history: structuredClone(job.request.history),
    targetId: job.request.target?.id ?? null,
  }),
  stepPmi: job => ({ kind: job.kind, request: structuredClone(job.request) }),
  surfaceBody: job => {
    const r = job.request
    return r.action === 'thicken'
      ? { kind: job.kind, operation: r.thicknessMm > 0 ? 1 : -1, tolerance: r.normalToleranceMm }
      : { kind: job.kind, operation: r.action === 'capture' ? r.operation : r.snapshot.operation, tolerance: 0 }
  },
  surfaceAudit: job => ({ kind: job.kind, query: { ...job.query } }),
  stepImportSplines: job => ({ kind: job.kind, family: job.family }),
  stepExport: job => ({
    kind: job.kind,
    scope: job.request.scope === 'splines' ? job.request.geometry.kind : job.request.scope,
  }),
  fullRoundExchange: job => ({ kind: job.kind, cursor: job.history.cursor }),
  graphSnapshot: job => ({
    kind: job.kind,
    operation: job.request.action === 'capture' ? job.request.operation : job.request.snapshot.operation,
  }),
  periodicBand: job => ({ kind: job.kind, sourceKey: periodicBandSourceKey(job.request) }),
  periodicStockIntersection: job => ({ kind: job.kind, sourceKey: periodicStockIntersectionSourceKey(job.request) }),
  closedSsNetworkBoolean: job => ({ kind: job.kind, ...closedSsNetworkBooleanExpectation(job.request) }),
  offsetDeviation: job => ({
    kind: job.kind,
    options: { tolerance: job.options.tolerance, maxCells: job.options.maxCells },
  }),
  minkowski3d: job => ({
    kind: job.kind,
    createdId: job.options.createdId,
    bodyIds: job.document.bodies.map(b => b.id),
    sourceKinds: job.options.ids.map(id => (job.document.bodies.find(b => b.id === id)?.brep ? 'brep' : 'mesh')),
    sourceSizes: job.options.ids.map(id => {
      const m = job.document.bodies.find(b => b.id === id)?.mesh
      return [m?.positions.length ?? 0, m?.indices.length ?? 0]
    }),
  }),
  surfaceBuild: job => ({
    kind: job.kind,
    ...(job.options.kind === 'nurbs-runout'
      ? job.options.axialBody
        ? { axialBodyId: job.options.id }
        : { runoutId: job.options.id }
      : {}),
  }),
  frozenGraphBodyDisplay: job => ({
    kind: job.kind,
    expected: frozenGraphExpectation(job.artifact, job.options),
    segments: job.segments,
  }),
  frozenGraphBodyRestore: job => ({ kind: job.kind, expected: frozenGraphExpectation(job.artifact, job.options) }),
  sourceGraphG2Preview: job => ({
    kind: job.kind,
    options: { ...job.options, maxWork: job.options.maxWork ?? 1000000 },
  }),
  g2RunoutSurface: job => ({
    kind: job.kind,
    maxCells: job.options.maxCells ?? 100000,
    maxExactWork: job.options.maxExactWork ?? 1000000,
    maxPatches: job.options.maxPatches ?? 256,
    tolerances: job.options.tolerances ?? [1e-7, 1e-5, 1e-4],
  }),
  sourceBodyRestore: job => ({ kind: job.kind, ...sourceBodyExpectation(job.options) }),
  profileBridgeChords: job => ({ kind: job.kind, ...profileBridgeChordExpectation(job.options) }),
  expressionShellInspect: job => ({ kind: job.kind, ...expressionInspectionExpectation(job.options) }),
  expressionShellRestore: job => ({ kind: job.kind, ...expressionShellExpectation(job.options) }),
  partialAnnularPreview: job => ({
    kind: job.kind,
    id: job.body.id,
    bodyIdentity: job.body.brep?.topologyIds?.bodies[0],
  }),
  profileIntersections: job => ({ kind: job.kind, loops: structuredClone(job.loops), options: { ...job.options } }),
  profilePrepare: job => ({
    kind: job.kind,
    chainSegments: job.ids.map(id => {
      if (job.document.curves?.some(c => c.id === id)) return 1
      const s = job.document.sketches.find(s => s.id === id)
      return s?.analytic?.kind === 'arc'
        ? Math.ceil(Math.abs(s.analytic.sweep) / 90)
        : Math.max(0, (s?.points.length ?? 0) - 1)
    }),
  }),
  trimmedCurveOffset: job => ({
    kind: job.kind,
    createdId: job.options.createdId,
    fillRule: job.options.fillRule,
    toleranceMm: job.options.toleranceMm,
    intersectionToleranceMm: job.options.intersectionToleranceMm,
  }),
  wholeWall: job => ({ kind: job.kind, ...wholeWallExpectation(job.options) }),
  materialWall: job => ({ kind: job.kind, ...materialWallExpectation(job.options) }),
  materialSegment: job => ({
    kind: job.kind,
    ...materialExpectation(job.options, 'segment'),
  }),
  materialChord: job => ({
    kind: job.kind,
    ...materialExpectation(job.options, 'chord'),
  }),
  solidDistance: job => ({ kind: job.kind, ...solidDistanceExpectation(job.options) }),
  selfIntersection: job => ({
    kind: job.kind,
    ...selfIntersectionExpectation(job.model, job.toleranceUv, job.limits, job.maxSpans, job.boundaryAudit),
  }),
  faceContacts: job => ({ kind: job.kind, ...faceContactExpectation(job.model, job.toleranceUv, job.limits) }),
  boundaryAgreement: job => ({ kind: job.kind, ...boundaryExpectation(job.model, job.maxCells) }),
  shellDistance: job => {
    const o = job.options
    return {
      kind: job.kind,
      domains: [o.a, o.b].map(m =>
        m.faces.map(({ surface: s }) => [
          [s.knotsU[s.degreeU]!, s.knotsU[s.controlPoints.length]!],
          [s.knotsV[s.degreeV]!, s.knotsV[s.controlPoints[0]?.length ?? 0]!],
        ]),
      ),
      toleranceMm: o.toleranceMm,
      toleranceUv: o.toleranceUv,
      maxCells: o.maxCells,
      maxDomainCells: o.maxDomainCells,
    }
  },
  faceDistance: job => {
    const o = job.options
    return {
      kind: job.kind,
      domains: [o.a.faces[o.faceA]?.surface, o.b.faces[o.faceB]?.surface].map(s =>
        s
          ? [
              [s.knotsU[s.degreeU]!, s.knotsU[s.controlPoints.length]!],
              [s.knotsV[s.degreeV]!, s.knotsV[s.controlPoints[0]?.length ?? 0]!],
            ]
          : [],
      ),
      toleranceMm: o.toleranceMm,
      toleranceUv: o.toleranceUv,
      maxCells: o.maxCells,
      maxDomainCells: o.maxDomainCells,
    }
  },
  offsetContactQualification: job => ({ kind: job.kind, ...contactQualificationExpectation(job.options) }),
  offsetEnvelopeFit: job => ({ kind: job.kind, ...envelopeFitExpectation(job.options) }),
  offsetEnvelope: job => {
    const tangent = BUILDERS.offsetContactTangent({ kind: 'offsetContactTangent', options: job.options })
    return { kind: job.kind, tangent, radiusMm: Math.abs(job.options.distances[0]), maxCells: job.options.maxCells }
  },
  offsetContactTangent: job => {
    const band = BUILDERS.offsetContactBand({ kind: 'offsetContactBand', options: job.options })
    return { ...band, kind: job.kind }
  },
  offsetSourceBoundary: job => {
    const o = job.options,
      trim = BUILDERS.trimmedOffsetContactBand({ kind: 'trimmedOffsetContactBand', options: o })
    return {
      kind: job.kind,
      trim,
      addresses: [o.firstLoops, o.secondLoops].flatMap((loops, side) =>
        loops.flatMap((loop, li) => loop.map((_, ci) => [side, li, ci] as [number, number, number])),
      ),
      toleranceMm: o.toleranceMm,
      maxExactWork: o.maxExactWork,
      maxAgreementCells: o.maxAgreementCells,
    }
  },
  trimmedOffsetContactBand: job => {
    const o = job.options,
      band = BUILDERS.offsetContactBand({ kind: 'offsetContactBand', options: o })
    return {
      ...band,
      kind: job.kind,
      maxPairs: o.maxPairs,
      maxCells: o.maxCells,
      maxDomainCells: o.maxDomainCells,
      loopCounts: [o.firstLoops.length, o.secondLoops.length],
    }
  },
  offsetContactBand: job => {
    const o = job.options,
      first: [[number, number], [number, number]] = [o.firstOther, o.firstOther]
    first[o.fixedAxis] = o.fixedInterval
    return {
      kind: job.kind,
      fixedAxis: o.fixedAxis,
      domains: [first.map(r => [r[0], r[1]]) as typeof first, o.secondDomain.map(r => [r[0], r[1]]) as typeof first],
    }
  },
  surfaceDistance: job => ({
    kind: job.kind,
    domains: [job.a, job.b].map(s => [
      [s.knotsU[s.degreeU]!, s.knotsU[s.controlPoints.length]!],
      [s.knotsV[s.degreeV]!, s.knotsV[s.controlPoints[0]?.length ?? 0]!],
    ]),
    toleranceMm: job.toleranceMm,
    maxCells: job.maxCells,
  }),
  curveDistance: job => ({
    kind: job.kind,
    dimension: job.a.controlPoints[0]?.length ?? 0,
    domains: [job.a, job.b].map(c => [c.knots[c.degree]!, c.knots[c.controlPoints.length]!]),
    toleranceMm: job.toleranceMm,
    maxCells: job.maxCells,
  }),
  sketchSnaps: job => {
    const s = job.sketch,
      n = s.retainedProfile ? s.retainedProfile.loops.reduce((sum, loop) => sum + loop.length, 0) : s.points.length
    return {
      kind: job.kind,
      maxPoints: s.retainedProfile ? n * 3 : s.analytic ? 5 : n * 2 + 2,
      maxSegments: s.retainedProfile
        ? s.retainedProfile.loops
            .flat()
            .reduce((sum, c) => sum + (c.controlPoints.length - c.degree) * (c.degree === 1 ? 1 : 16), 0)
        : s.analytic
          ? 0
          : n,
      maxCircles: !s.retainedProfile && s.analytic ? 1 : 0,
    }
  },
  bodySnaps: job => {
    const edges = job.body.brep?.edges.length ?? job.body.mesh.indices.length
    return { kind: job.kind, maxPoints: edges * 4 + job.body.mesh.indices.length / 3 + 1, maxSegments: edges * 16 }
  },
  bodyEdges: job => ({
    kind: job.kind,
    vertices: job.body.brep?.vertices.length ?? job.body.mesh.positions.length / 3,
    edges: job.body.brep?.edges.length ?? job.body.mesh.indices.length,
    exact: !!job.body.brep,
  }),
  topology: job => ({
    kind: job.kind,
    vertices: job.mesh.positions.length / 3,
    triangles: job.mesh.indices.length / 3,
  }),
  curveChainInspection: job => ({
    kind: job.kind,
    maxPairs: job.maxPairs,
    segments: job.ids.reduce(
      (n, id) => n + (job.document.curves?.find(c => c.id === id)?.curve.controlPoints.length ?? 1) - 1,
      0,
    ),
  }),
  curveDisplay: job => ({ kind: job.kind, dimension: job.curve.controlPoints[0]?.length ?? 0 }),
  profileDisplay: job => ({
    kind: job.kind,
    counts: job.profile.loops.map(loop => loop.reduce((n, c) => n + (c.degree === 1 ? 1 : 24), 0)),
  }),
  surfaceMesh: job => ({ kind: job.kind, u: job.item.segmentsU, v: job.item.segmentsV }),
  surfaceBoundary: job => ({ kind: job.kind, samples: job.options.samples }),
  displayMesh: job => ({ kind: job.kind, triangles: job.mesh.indices.length / 3 }),
  brepTool: job => ({ kind: job.kind, id: job.options.id, operation: job.options.kind }),
  meshContacts: job => ({
    kind: job.kind,
    triangles: job.mesh.indices.length / 3,
    maxWork: job.maxWork ?? 200_000,
    maxContacts: job.maxContacts ?? 10_000,
  }),
  meshManifold: job => ({
    kind: job.kind,
    objects: job.objects.map(object => ({
      id: object.id,
      vertices: object.mesh.positions.length / 3,
      triangles: object.mesh.indices.length / 3,
    })),
  }),
  meshRepair: job => ({
    kind: job.kind,
    vertices: job.mesh.positions.length / 3,
    triangles: job.mesh.indices.length / 3,
  }),
  meshBoolean: job => ({
    kind: job.kind,
    operation: job.operation,
    weldEpsilonMm: job.options?.weldEpsilonMm ?? MANIFOLD_BOOLEAN_DEFAULT_OPTIONS.weldEpsilonMm,
    relativeTolerance: job.options?.relativeTolerance ?? MANIFOLD_BOOLEAN_DEFAULT_OPTIONS.relativeTolerance,
    vertices: [job.a, job.b].map(mesh => mesh.positions.length / 3) as [number, number],
    triangles: [job.a, job.b].map(mesh => mesh.indices.length / 3) as [number, number],
  }),
  meshImport: job => ({
    kind: job.kind,
    repair: job.options.repair ?? (job.options.weld === false ? 'none' : 'conservative'),
  }),
  meshConvert: job => ({
    kind: job.kind,
    fileName: job.fileName,
    byteLength: job.input.byteLength,
    target: job.target,
    repair: job.options.repair ?? (job.options.weld === false ? 'none' : 'conservative'),
  }),
  meshExport: job => {
    if (Array.isArray(job.mesh))
      return {
        kind: job.kind,
        target: job.target,
        vertices: job.mesh.reduce((sum, mesh) => sum + mesh.vertices.length / 6, 0),
        triangles: job.mesh.reduce((sum, mesh) => sum + mesh.indices.length / 3, 0),
      }
    const mesh = job.mesh as PolygonMesh
    return {
      kind: job.kind,
      target: job.target,
      vertices: mesh.positions.length / 3,
      triangles: mesh.indices.length / 3,
    }
  },
  bondedSolid: job => {
    const m = parseBondedSolidInput(job.inputJson)
    return { kind: job.kind, nodes: m.nodesMm.length, tets: m.tets.length, bonds: m.bonds.length }
  },
  trussField: job => ({ kind: job.kind, members: job.model.members.length }),
  trussScreening: job => ({ kind: job.kind, members: job.model.members.length, responses: job.responses.length }),
  printStrengthProfile: job => ({ kind: job.kind, profile: { ...job.profile } }),
  trussTopology: job => ({
    kind: job.kind,
    nodes: job.model.nodesMm.length,
    members: job.model.members.length,
    cases: job.cases.length,
  }),
  truss: job => ({ kind: job.kind, nodes: job.model.nodesMm.length, members: job.model.members.length }),
  structuralSections: job => ({ kind: job.kind, axis: job.axis, stations: [...job.stations] }),
}

export function mainSolidExpectation(job: MainSolidJob): MainSolidExpectation {
  const build = BUILDERS[job.kind] as ((job: MainSolidJob) => MainSolidExpectation) | undefined
  return build ? build(job) : ({ kind: job.kind } as MainSolidExpectation)
}
