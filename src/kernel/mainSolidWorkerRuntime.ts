import { qualifyIsolatedSsContact } from './isolatedSsContact'
import { qualifyPeriodicBand, intersectPeriodicStockBand } from './periodicBand'
import { assembleClosedSsNetworkBoolean } from './closedSsBoolean'
import { restoreFrozenGraphBody, displayFrozenGraphBody } from './frozenGraphBody'
import { inspectNurbsOffsetDeviation } from './nurbsOffsetDeviation'
import { measureSurfaceDeviation } from './surfaceDeviation'
import { blendSurfaces } from './surfaceBlend'
import { smoothBody } from './smoothBody'
import { createSourceGraphG2Preview } from './sourceGraphG2Preview'
import { createG2RunoutSurface } from './geometricG2'
import { executeDirectTransaction } from '../app/directTransactions'
import { inspectProfileBridgeChords } from './nurbsProfileBridgeChords'
import { inspectExpressionShell } from './expressionShellInspection'
import { restoreExpressionShell } from './expressionShell'
import { restoreSourceBody } from './sourceBody'
import { qualifyNurbsOffsetContacts } from './nurbsOffsetContactQualification'
import { fitNurbsOffsetEnvelope } from './nurbsOffsetEnvelopeFit'
import {
  certifyNurbsOffsetEnvelope,
  certifyNurbsOffsetContactTangent,
  certifyNurbsOffsetSourceBoundary,
  certifyTrimmedNurbsOffsetContactBand,
  certifyNurbsOffsetContactBand,
} from './nurbsSurfaceOffset'
import { inspectWholeWall } from './solidWholeWall'
import { inspectMaterialWall } from './solidMaterialWall'
import { inspectMaterialSegment, inspectMaterialChord } from './solidMaterialVolume'
import { inspectProfileIntersections } from './geometry/profileIntersections'
import { measureSolidDistance } from './solidDistance'
import { inspectSelfIntersection } from './solidSelfIntersection'
import { inspectFaceContacts } from './solidFaceContacts'
import { inspectBoundaryAgreement } from './solidBoundaryAgreement'
import { measureNurbsSurfaceDistance } from './nurbsSurface'
import { measureNurbsCurveDistance } from './nurbsCurve'
import { sketchSnapGeometry } from '../app/modelingSnaps'
import { bodySnapGeometry } from './solidSnapGeometry'
import { prepareSolidFaceSketch } from './solidFaceSketch'
import { stringifyMeshJson } from '../exchange/meshJson'
import { solidTopology } from '../app/directSolidTools'
import { retainedProfileDisplay } from '../app/retainedSketchProfile'
import { tessellateSolidNurbsSurface, sampleSolidNurbsCurve } from './solidNurbs'
import { measureSurfaceBoundaries } from './solidSurfaceDiagnostics'
import {
  measureSolidVertices,
  measureSolidManifoldMetrics,
  measureSolidEdgeCurvature,
  measureFaceDistance,
  measureShellDistance,
} from './solidMeasurements'
import { booleanMeshObjectsDetailed, repairMeshObject } from './meshEditing'
import { runMeshTool } from './meshTools'
import { sectionScene, silhouetteScene } from './sceneSection'
import { inspectMeshManifoldObjects } from './meshManifoldDefects'
import { addSolidPrimitive } from './solidPrimitive'
import { prepareSolidDisplay } from './solidDisplayPreparation'
import { SolidInstanceBatchCache } from './solidInstanceBatchCache'
import { parseDirectDocument, serializeDirectDocument, type DirectDocument } from '../app/directModeling'
import { applySolidBrepTool } from './solidBrepTool'
import { applySolidPointEdit } from './solidPointEdit'
import { applySolidSketchEdit } from './solidSketchEdit'
import { applySolidBoolean } from './solidBoolean'
import { applySolidSceneEdit } from './solidSceneEdit'
import { matchSolidCurve } from './solidCurveMatching'
import { editSolidSurfaces, loadSolidActions } from '../forma/solidActions.mjs'
import { DirectInputError, errorCode } from '../i18n/kernelErrors'
import { installSolidGeometryHost, withKernelRefusals } from '../forma/solidGeometryHost.mjs'
import { buildSolidSurface } from './solidSurfaceConstruction'
import { refitSolidNurbs } from './solidCurveReduction'
import { prepareSolidProfile } from './solidProfilePreparation'
import { applySolidProfileEdit } from './solidProfileEdit'
import { normalizePolygonMesh } from './geometry/polygon'
import { applySolidFullRound, restoreSolidFullRoundBodies } from './solidFullRound'
import { applySolidRevolve } from './solidRevolve'
import { applyDirectExtrusionProfile } from '../app/directExtrusion'
import { inspectSolidIntersections } from './solidDiagnostics'
import { solveBondedSolid } from './bondedSolid'
import { inspectStructuralSections } from './structuralSections'
import { inspectCadPairs } from './cadInspection'
import { cadOperation } from './cadWorkbench'
import { mainOperation } from '../app/mainModeling'
import { optimizeTrussTopology, solveTruss } from './trussAnalysis'
import { trussFieldMeshes } from './trussFieldMeshes'
import { evaluateThermalStrength, screenTrussMembers, validatePrintStrengthProfile } from './trussScreening'
import { listStructuralProfiles, lookupStructuralProfile } from './structuralProfiles'
import { spatialGraph } from './solidLightening'
import { flattenGroupGeometry } from './meshFlatten'
import {
  checkLatticeGraphInput,
  checkLatticeGraphMeshInput,
  isNominalLatticeGraph,
} from '../fabrication/latticeGraphProtocol'
import { callGeometryRust, warmGeometryKernel } from './geometry/kernel'
import { watchKernel } from './geometry/kernelWatch'
import { kernelProgress } from './kernelProgress'
import { prepareMainSolidTransfer } from './mainSolidWorkerTransport'
import { createWorkerHandler } from '../core/workerHandlerRuntime'
import { directDocumentDelta, directSnapshotDelta, snapshotReusableInstances } from './directDocumentDelta'
import { documentAnswer, jobDocument, withJobDocument } from './mainSolidDocumentWire'
import { resolvedInstanceGeometry } from './solidInstances'
import {
  MAIN_SOLID_JOB_KINDS,
  isRetainedCadJob,
  isResidentDocumentRef,
  type MainSolidJob,
  type MainSolidProgress,
  type MainSolidProgressMessage,
  type MainSolidRequest,
  type MainSolidResponse,
  type MainSolidResults,
} from './mainSolidProtocol'
/** Run the authoritative history parser here so the UI can commit without re-validating on its thread. */
installSolidGeometryHost(requestJson => {
  const { op, ...args } = JSON.parse(requestJson) as { op: string } & Record<string, unknown>
  return stringifyMeshJson(callGeometryRust(op, args)) ?? 'null'
})
/** The kernel reports an empty result by one code; which edit emptied the body tells the user what to change. */
function bodyEditRefusal(error: unknown, operation: string): unknown {
  const message = error instanceof Error ? error.message : String(error)
  const missed = operation === 'split' && message === 'The plane must intersect the body.'
  if (!missed && errorCode(error) !== 'BREP_OPERATION_FAILED') return error
  if (operation === 'push') return new DirectInputError('DIRECT_PUSH_CONSUMES', message, 'distance')
  if (operation === 'split') return new DirectInputError('DIRECT_SPLIT_MISSES', message, 'distance')
  return error
}
const validatedDocumentResult = <T extends { document: DirectDocument }>(result: T): T => ({
  ...result,
  document: parseDirectDocument(serializeDirectDocument(result.document), instanceCache),
})
/** The document of the last request that came as snapshot text. Commands of one preview name the same
 * state again and again, so its text is parsed once. Operations never change it and answer with
 * buffers of their own. */
let heldDocument: { text: string; document: DirectDocument } | null = null
async function executeRequest(
  { job, documentText, documentDelta }: MainSolidRequest,
  onProgress: (progress: MainSolidProgress) => void,
): Promise<MainSolidResults[keyof MainSolidResults]> {
  if (documentText !== undefined) {
    if (heldDocument?.text !== documentText) {
      heldDocument = null
      heldDocument = { text: documentText, document: parseDirectDocument(documentText, instanceCache) }
    }
    job = withJobDocument(job, heldDocument.document)
  }
  const base = documentDelta ? jobDocument(job) : undefined
  const result = await execute(job, onProgress)
  return base ? documentAnswer(base, result) : result
}
/** The last restored document stays resident with its snapshot text: Undo/Redo steps that start
 * from it (the client's base is that text) reuse its resolved linked instances instead of
 * resolving and copying them again. Worker-private; never mutated after it is stored. */
let residentRestore: { text: string; document: DirectDocument } | null = null
const restoreDocumentResult = (job: { text: string; base?: string; verifyNative?: true }): DirectDocument => {
  let reuse: Map<string, Pick<DirectDocument['bodies'][number], 'mesh' | 'brep'>> | undefined
  // The state before the last command is still here when Undo comes to this worker. The answer
  // takes its buffers along, so it is no longer held.
  const before = !job.verifyNative && heldDocument?.text === job.text ? heldDocument.document : undefined
  if (before) heldDocument = null
  else if (typeof job.base === 'string' && residentRestore?.text === job.base && job.text.includes('"instance"')) {
    const ids = snapshotReusableInstances(job.base, job.text)
    if (ids.size) {
      reuse = new Map()
      for (const body of residentRestore.document.bodies)
        if (ids.has(body.id)) reuse.set(body.id, resolvedInstanceGeometry(body))
    }
  }
  residentRestore = null
  const parsed = before ?? parseDirectDocument(job.text, instanceCache, reuse),
    next = job.verifyNative ? restoreSolidFullRoundBodies(parsed) : parsed
  // A commit payload (`DirectHistory.commitPayload`) is not always the canonical snapshot text
  // the client later names as `base`; keep the canonical form so the next commit or Undo/Redo
  // from this state finds it. Only linked instances benefit, so other documents keep the text.
  residentRestore = { text: job.text.includes('"instance"') ? serializeDirectDocument(next) : job.text, document: next }
  if (typeof job.base !== 'string') return next
  return (directSnapshotDelta(job.base, job.text, next) as unknown as DirectDocument | undefined) ?? next
}
async function execute(
  job: MainSolidJob,
  onProgress?: (progress: MainSolidProgress) => void,
): Promise<MainSolidResults[keyof MainSolidResults]> {
  if (isRetainedCadJob(job)) return (await import('./retainedCad')).executeRetainedCad(job)
  switch (job.kind) {
    case 'frozenGraphBodyDisplay':
      return displayFrozenGraphBody(job.artifact, job.segments, job.options)
    case 'isolatedSsContact':
      return qualifyIsolatedSsContact(job.request)
    case 'periodicBand':
      return qualifyPeriodicBand(job.request)
    case 'periodicStockIntersection':
      return intersectPeriodicStockBand(job.request)
    case 'closedSsNetworkBoolean':
      return assembleClosedSsNetworkBoolean(job.request)
    case 'frozenGraphBodyRestore':
      return restoreFrozenGraphBody(job.artifact, job.options)
    case 'sourceGraphG2Preview':
      return createSourceGraphG2Preview(job.sources, job.width, job.options)
    case 'g2RunoutSurface':
      return createG2RunoutSurface(job.source, job.plane, job.targetPcurve, job.options)
    case 'minkowski3d':
      return validatedDocumentResult((await import('./solidMinkowski')).applySolidMinkowski(job.document, job.options))
    case 'animationFrames':
      return (await import('../exchange/assemblyFrameExport')).exportAssemblyFrames(
        job.document,
        job.animation,
        job.fps,
      )
    case 'animationSample':
      return (await import('../app/assemblyAnimation')).sampleAssemblyAnimation(job.document, job.animation, job.time)
    case 'drawingPdf':
      return (await import('../app/drawingSheets')).vectorDrawingPdf(job.sheets)
    case 'drawingSheets':
      return (await import('../app/drawingSheets')).createDrawingSheets(job.bodies, job.options)
    case 'transaction':
      return executeDirectTransaction(job.document, job.script)
    case 'profileBridgeChords':
      return inspectProfileBridgeChords(job.options)
    case 'expressionShellInspect':
      return inspectExpressionShell(job.options)
    case 'expressionShellRestore':
      return restoreExpressionShell(job.options)
    case 'sourceBodyRestore':
      return restoreSourceBody(job.options)
    case 'sketchSnaps':
      return sketchSnapGeometry(job.sketch)
    case 'bodySnaps':
      return bodySnapGeometry(job.body)
    case 'faceSketch':
      return prepareSolidFaceSketch(job.body, job.face)
    case 'bodyEdges':
      return JSON.parse((await loadSolidActions()).solidBodyEdges(stringifyMeshJson(job.body)))
    case 'topology':
      return solidTopology(job.mesh)
    case 'curveDisplay':
      return sampleSolidNurbsCurve(job.curve)
    case 'profileDisplay':
      return retainedProfileDisplay(job.profile)
    case 'surfaceMesh':
      return tessellateSolidNurbsSurface(job.item)
    case 'surfaceBoundary':
      return measureSurfaceBoundaries(job.a, job.b, job.options)
    case 'selfIntersection':
      return inspectSelfIntersection(job.model, job.toleranceUv, job.limits, job.maxSpans, job.boundaryAudit)
    case 'faceContacts':
      return inspectFaceContacts(job.model, job.toleranceUv, job.limits)
    case 'boundaryAgreement':
      return inspectBoundaryAgreement(job.model, job.maxCells)
    case 'wholeWall':
      return inspectWholeWall(job.options)
    case 'materialWall':
      return inspectMaterialWall(job.options)
    case 'materialSegment':
      return inspectMaterialSegment(job.options)
    case 'materialChord':
      return inspectMaterialChord(job.options)
    case 'solidDistance':
      return measureSolidDistance(job.options)
    case 'shellDistance':
      return measureShellDistance(job.options)
    case 'faceDistance':
      return measureFaceDistance(job.options)
    case 'offsetContactQualification':
      return qualifyNurbsOffsetContacts(job.options)
    case 'offsetEnvelopeFit':
      return fitNurbsOffsetEnvelope(job.options)
    case 'offsetEnvelope':
      return certifyNurbsOffsetEnvelope(job.options)
    case 'offsetContactTangent':
      return certifyNurbsOffsetContactTangent(job.options)
    case 'offsetSourceBoundary':
      return certifyNurbsOffsetSourceBoundary(job.options)
    case 'trimmedOffsetContactBand':
      return certifyTrimmedNurbsOffsetContactBand(job.options)
    case 'surfaceDeviation':
      return measureSurfaceDeviation(job.options)
    case 'surfaceBlend':
      return blendSurfaces(job.options)
    case 'smoothBody':
      return smoothBody(job.options)
    case 'offsetDeviation':
      return inspectNurbsOffsetDeviation(job.options)
    case 'offsetContactBand':
      return certifyNurbsOffsetContactBand(job.options)
    case 'surfaceDistance':
      return measureNurbsSurfaceDistance(job.a, job.b, job.toleranceMm, job.maxCells)
    case 'curveDistance':
      return measureNurbsCurveDistance(job.a, job.b, job.toleranceMm, job.maxCells)
    case 'measureVertices':
      return measureSolidVertices(job.a, job.indexA, job.b, job.indexB)
    case 'manifoldMetrics':
      return measureSolidManifoldMetrics(job.mesh)
    case 'meshManifold':
      return inspectMeshManifoldObjects(job.objects, onProgress)
    case 'meshRepair':
      return repairMeshObject(job.mesh, onProgress)
    case 'meshTool':
      return runMeshTool(job.mesh, job.request, job.other)
    case 'sceneSection':
      return job.at === null ? silhouetteScene(job.meshes, job.axis) : sectionScene(job.meshes, job.axis, job.at)
    case 'meshBoolean':
      return booleanMeshObjectsDetailed(job.a, job.b, job.operation, onProgress, job.options)
    case 'meshImport':
      return (await import('../exchange/meshImport')).importMeshFile(job.fileName, job.input, job.options, onProgress)
    case 'meshConvert':
      return (await import('../exchange/meshConvert')).convertMeshFile(
        job.fileName,
        job.input,
        job.target,
        job.options,
        onProgress,
      )
    case 'meshExport':
      return (await import('../exchange/meshConvert')).exportMesh(job.mesh, job.target, job.options, onProgress)
    case 'measureEdge':
      return measureSolidEdgeCurvature(job.body, job.edge, job.parameter)
    case 'primitive':
      return addSolidPrimitive(job.document, job.options)
    case 'displayMesh':
      return prepareSolidDisplay(job.mesh, job.brep, job.segments)
    case 'restoreDocument':
      return restoreDocumentResult(job)
    case 'rushGraphImport':
      return (await import('../exchange/solidRushGraphImport')).importSolidRushGraph(job.document, job.text, job.group)
    case 'brepTool':
      return applySolidBrepTool(job.document, job.options)
    case 'curveChainInspection':
      return (await import('../app/inspectCurrentCurveChain')).inspectCurrentCurveChain(
        job.document,
        job.ids,
        job.maxPairs,
      )
    case 'trimmedCurveOffset':
      return (await import('./solidTrimmedCurveOffset')).offsetTrimmedSolidCurve(job.document, job.options)
    case 'curveOffset':
      return (await import('./solidCurveOffset')).offsetSolidCurve(job.document, job.options)
    case 'nurbsEdit':
      return (await import('./solidNurbsEdit')).applySolidNurbsEdit(job.document, job.options)
    case 'pointEdit': {
      const base = residentBase(job)
      return residentResult(job, base, applySolidPointEdit(base, job.options))
    }
    case 'sketchEdit':
      return applySolidSketchEdit(job.document, job.options)
    case 'boolean':
      return validatedDocumentResult(applySolidBoolean(job.document, job.options))
    case 'sceneEdit': {
      const base = residentBase(job)
      return residentResult(
        job,
        base,
        parseDirectDocument(
          serializeDirectDocument(applySolidSceneEdit(base, job.options, instanceCache)),
          instanceCache,
        ),
      )
    }
    case 'curveMatch':
      return matchSolidCurve(...job.args)
    case 'surfaceMatch':
      return editSolidSurfaces(false, ...job.args)
    case 'seamPrepare':
      return editSolidSurfaces(true, ...job.args)
    case 'surfaceBuild':
      return buildSolidSurface(job.document, job.options)
    case 'nurbsRefit':
      return refitSolidNurbs(job.document, job.options)
    case 'profileIntersections':
      return inspectProfileIntersections(job.loops, job.options)
    case 'profilePrepare':
      return prepareSolidProfile(job.document, job.ids, job.tolerance)
    case 'profileEdit':
      return applySolidProfileEdit(job.document, job.options)
    case 'partialAnnularPreview': {
      const kernel = await loadSolidActions()
      const preview = JSON.parse(
        withKernelRefusals(() => kernel.partialAnnularPreview(stringifyMeshJson(job.body), job.edge, job.radius)),
      )
      preview.body.mesh = normalizePolygonMesh(preview.body.mesh)
      return preview
    }
    case 'bodyEdit': {
      if (
        job.options.operation === 'hole' ||
        (job.options.operation === 'shell' && job.options.shellDirection !== undefined)
      )
        return (await import('./solidBodyEdit')).applySolidBodyEdit(job.document, job.options)
      const kernel = await loadSolidActions()
      let result: string
      try {
        result = withKernelRefusals(() =>
          kernel.planarBodyEdit(serializeDirectDocument(job.document), JSON.stringify(job.options)),
        )
      } catch (error) {
        throw bodyEditRefusal(error, job.options.operation)
      }
      return parseDirectDocument(result, instanceCache)
    }
    case 'fullRound':
      return applySolidFullRound(job.document, job.options)
    case 'revolve':
      return applySolidRevolve(job.document, job.options)
    case 'extrusion':
      return applyDirectExtrusionProfile(job.document, job.options)
    case 'bondedSolid':
      return solveBondedSolid(job.inputJson)
    case 'structuralSections': {
      checkLatticeGraphMeshInput(job.mesh)
      return inspectStructuralSections(flattenGroupGeometry([job.mesh]), job.axis, job.stations)
    }
    case 'meshContacts':
      return inspectSolidIntersections(job.mesh, { maxWork: job.maxWork, maxContacts: job.maxContacts })
    case 'inspect':
      return inspectCadPairs(job.bodies)
    case 'cad':
      return cadOperation(job.document, job.options)
    case 'main':
      return mainOperation(job.meshes, job.selected, job.hit, job.operation, job.parameters)
    case 'truss':
      return solveTruss(job.model)
    case 'trussField':
      return trussFieldMeshes(job.model, job.result, job.markerMm)
    case 'trussScreening':
      return screenTrussMembers(job.model, job.responses, job.limits)
    case 'printStrengthProfile':
      return validatePrintStrengthProfile(job.profile)
    case 'solidStrength':
      return (await import('./solidStrength')).solveSolidStrength(job.request)
    case 'solidLighten':
      return (await import('./solidLighten')).lightenSolid(job.request)
    case 'thermalStrength':
      return evaluateThermalStrength(job.request)
    case 'trussTopology':
      return optimizeTrussTopology(job.model, job.cases, job.options)
    case 'structuralProfiles':
      return listStructuralProfiles().map(profile => lookupStructuralProfile(profile.designation))
    case 'latticeGraph': {
      checkLatticeGraphInput(job.mesh, job.options)
      const graph = {
        modelKind: 'nominal-bounding-box-axial' as const,
        ...spatialGraph({ id: 'nominal', name: 'Nominal graph', mesh: flattenGroupGeometry([job.mesh]) }, job.options),
      }
      if (!isNominalLatticeGraph(graph))
        throw new Error('Graph needs distinct nodes and 3D bounds; maximum 125 nodes, 400 members.')
      return graph
    }
  }
}
export function createMainSolidWorkerHandler(
  post: (response: MainSolidResponse, transfer?: ArrayBuffer[]) => void,
  postProgress: (response: MainSolidProgressMessage) => void = () => {},
) {
  let kernelWarm = false
  const timing = new Map<number, { warmupMs: number; executeMs: number; prepareMs: number }>()
  return createWorkerHandler<MainSolidRequest, MainSolidResponse, MainSolidResults[keyof MainSolidResults]>(post, {
    validate: value => {
      const request = value as Partial<MainSolidRequest> | null
      if (
        !request ||
        request.version !== 1 ||
        !Number.isSafeInteger(request.id) ||
        request.id! < 1 ||
        !request.job ||
        !Object.prototype.hasOwnProperty.call(MAIN_SOLID_JOB_KINDS, request.job.kind)
      )
        return null
      return request as MainSolidRequest
    },
    busyError: { name: 'Error', code: 'CAD_BUSY', message: 'CAD worker is busy' },
    beforeExecute: async request => {
      if (request.job.kind === 'surfaceMatch' || request.job.kind === 'seamPrepare') {
        const start = performance.now()
        await loadSolidActions()
        if (request.traceTiming)
          timing.set(request.id, { warmupMs: performance.now() - start, executeMs: 0, prepareMs: 0 })
        return
      }
      if (request.traceTiming !== true) {
        if (!kernelWarm) {
          await warmGeometryKernel()
          kernelWarm = true
        }
        return
      }
      const entry = { warmupMs: 0, executeMs: 0, prepareMs: 0 }
      timing.set(request.id, entry)
      const start = performance.now()
      try {
        await warmGeometryKernel()
      } finally {
        entry.warmupMs = performance.now() - start
      }
    },
    execute: async request => {
      // A job that tells of its own steps is not interrupted by the percents of its kernel requests.
      let tells = false
      const onProgress = (progress: MainSolidProgress) => {
        tells = true
        postProgress({ version: 1, id: request.id, kind: request.job.kind, progress })
      }
      const release = watchKernel(
        kernelProgress(progress => {
          if (!tells) postProgress({ version: 1, id: request.id, kind: request.job.kind, progress })
        }),
      )
      const entry = timing.get(request.id),
        start = entry ? performance.now() : 0
      try {
        return await executeRequest(request, onProgress)
      } finally {
        release()
        if (entry) entry.executeMs = performance.now() - start
      }
    },
    success: (request, result) => {
      // Transfer only the freshly created response buffers; never the request's scene-owned ones.
      const entry = timing.get(request.id),
        start = entry ? performance.now() : 0
      const prepared = prepareMainSolidTransfer({
        version: 1,
        id: request.id,
        kind: request.job.kind,
        ok: true,
        result,
      })
      if (entry) {
        entry.prepareMs = performance.now() - start
        prepared.response.timing = entry
        timing.delete(request.id)
      }
      return { message: prepared.response, transfer: prepared.transfer }
    },
    failure: (request, error) => {
      const entry = error.code === 'CAD_BUSY' ? undefined : timing.get(request.id)
      if (entry) timing.delete(request.id)
      return {
        version: 1,
        id: request.id,
        kind: request.job.kind,
        ok: false,
        error,
        ...(entry ? { timing: entry } : {}),
      }
    },
  })
}
const instanceCache = new SolidInstanceBatchCache()
/** The base document of the current drag: sent once, then named by key on every move, so the
 * UI thread does not clone the whole scene per pointer event. One slot per worker realm. */
let residentDocument: { key: string; document: DirectDocument } | null = null
type ResidentJob = Extract<MainSolidJob, { kind: 'sceneEdit' | 'pointEdit' }>
function residentBase(job: ResidentJob): DirectDocument {
  const source = job.document
  if (isResidentDocumentRef(source)) {
    if (residentDocument?.key !== source.resident)
      throw Object.assign(Error('CAD worker does not hold the referenced document.'), { code: 'CAD_RESIDENT_MISSING' })
    return residentDocument.document
  }
  const document = typeof source === 'string' ? parseDirectDocument(source, instanceCache) : source
  if (typeof job.retainAs === 'string') residentDocument = { key: job.retainAs, document }
  return document
}
/** The client that asked for a delta rebuilds the document from its own copy of the base. */
const residentResult = (job: ResidentJob, base: DirectDocument, result: DirectDocument): DirectDocument =>
  job.delta === true ? (directDocumentDelta(base, result) as unknown as DirectDocument) : result
