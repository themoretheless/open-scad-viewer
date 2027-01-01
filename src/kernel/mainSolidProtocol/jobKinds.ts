import type { RetainedCadJob } from '../retainedCad'
import type { ClosedSsBooleanRequest } from '../closedSsBoolean'
import type { IsolatedSsContactRequest } from '../isolatedSsContact'
import type { PeriodicBandRequest, PeriodicStockIntersectionRequest } from '../periodicBand'
import type { FrozenGraphRestoreOptions } from '../frozenGraphBody'
import type { OffsetDeviationOptions } from '../nurbsOffsetDeviation'
import type { SurfaceDeviationOptions } from '../surfaceDeviation'
import type { SurfaceBlendOptions } from '../surfaceBlend'
import type { SmoothBodyOptions } from '../smoothBody'
import type { SourceGraphPreviewOptions } from '../sourceGraphG2Preview'
import type { SolidMinkowskiOptions } from '../solidMinkowski'
import type { createG2RunoutSurface } from '../geometricG2'
import type { AssemblyAnimation } from '../../app/assemblyAnimation'
import type { DrawingSheetOptions, DrawingSheet } from '../../app/drawingSheets'
import type { ProfileBridgeChordOptions } from '../nurbsProfileBridgeChords'
import type { ExpressionInspectionOptions } from '../expressionShellInspection'
import type { ExpressionShellOptions } from '../expressionShell'
import type { SourceBodyOptions } from '../sourceBody'
import type { OffsetContactQualificationOptions } from '../nurbsOffsetContactQualification'
import type { OffsetEnvelopeFitOptions } from '../nurbsOffsetEnvelopeFit'
import type {
  OffsetContactBandOptions,
  TrimmedOffsetContactBandOptions,
  OffsetSourceBoundaryOptions,
  OffsetEnvelopeOptions,
} from '../nurbsSurfaceOffset'
import type { WholeWallOptions } from '../solidWholeWall'
import type { MaterialWallOptions } from '../solidMaterialWall'
import type { MaterialOptions } from '../solidMaterialVolume'
import type { ProfileIntersectionOptions } from '../geometry/profileIntersections'
import type { TrimmedOffsetOptions } from '../solidTrimmedCurveOffset'
import type { SolidDistanceOptions } from '../solidDistance'
import type { FaceContactLimits } from '../solidFaceContacts'
import type { NurbsCurve } from '../nurbsCurve'
import type { BrepProfile } from '../geometry/brepProfile'
import type { SolidNurbsSurface } from '../solidNurbs'
import type { SurfaceBoundaryOptions } from '../solidSurfaceDiagnostics'
import type { NurbsSurface } from '../nurbsSurface'
import type { FaceDistanceOptions, ShellDistanceOptions } from '../solidMeasurements'
import type { SolidPrimitiveOptions } from '../solidPrimitive'
import type { NurbsBrep } from '../geometry/brep'
import type { SolidBrepToolOptions } from '../solidBrepTool'
import type { SolidNurbsEditOptions } from '../solidNurbsEdit'
import type { SolidCurveOffsetOptions } from '../solidCurveOffset'
import type { SolidPointEditOptions } from '../solidPointEdit'
import type { SolidSketchEditOptions } from '../solidSketchEdit'
import type { SolidBooleanOptions } from '../solidBoolean'
import type { SolidSceneEditOptions } from '../solidSceneEdit'
import type { matchSolidCurve } from '../solidCurveMatching'
import type { matchSolidSurface, prepareSolidSurfaceSeams } from '../solidSurfaceMatching'
import type { SolidSurfaceBuildOptions } from '../solidSurfaceConstruction'
import type { SolidNurbsRefitOptions } from '../solidCurveReduction'
import type { SolidProfileEditOptions } from '../solidProfileEdit'
import type { SolidBodyEditOptions } from '../solidBodyEdit'
import type { SolidFullRoundOptions } from '../solidFullRound'
import type { SolidRevolveOptions } from '../solidRevolve'
import type { DirectExtrusionOptions } from '../../app/directExtrusion'
import type { PolygonMesh } from '../geometry/polygon'
import type { MeshData } from '../../core/mesh'
import type { MeshManifoldObject } from '../meshManifoldDefects'
import type { ManifoldBooleanOp } from '../geometry/manifoldAnalysis'
import type { MeshImportOptions } from '../../exchange/meshImport'
import type { MeshConvertOptions, MeshExportInput, MeshExportOptions } from '../../exchange/meshConvert'
import type { CadOptions } from '../cadWorkbench'
import type { DirectBody, DirectSketch, DirectDocument } from '../../app/directModeling'
import type { MainOperation, MainParameters } from '../../app/mainModeling'
import type { PickHit } from '../../render/rendererContracts'
import type {
  TrussInput,
  TrussModel,
  TrussResponse,
  TrussTopologyLoadCase,
  TrussTopologyOptions,
} from '../trussAnalysis'
import type { AxialLimits, PrintStrengthProfile, ThermalStrengthRequest } from '../trussScreening'
import type { LatticeGraphMesh } from '../../fabrication/latticeGraphProtocol'
import type { LighteningOptions } from '../solidLightening'
import type { ResidentDocumentRef, ResidentDocumentOptions } from '../mainSolidProtocol'

export type MainSolidJob =
  | RetainedCadJob
  | { kind: 'offsetDeviation'; options: OffsetDeviationOptions }
  | { kind: 'surfaceDeviation'; options: SurfaceDeviationOptions }
  | { kind: 'surfaceBlend'; options: SurfaceBlendOptions }
  | { kind: 'smoothBody'; options: SmoothBodyOptions }
  | { kind: 'profileBridgeChords'; options: ProfileBridgeChordOptions }
  | { kind: 'expressionShellInspect'; options: ExpressionInspectionOptions }
  | { kind: 'expressionShellRestore'; options: ExpressionShellOptions }
  | { kind: 'sourceBodyRestore'; options: SourceBodyOptions }
  | { kind: 'offsetContactQualification'; options: OffsetContactQualificationOptions }
  | { kind: 'offsetEnvelopeFit'; options: OffsetEnvelopeFitOptions }
  | { kind: 'offsetEnvelope'; options: OffsetEnvelopeOptions }
  | { kind: 'offsetSourceBoundary'; options: OffsetSourceBoundaryOptions }
  | { kind: 'trimmedOffsetContactBand'; options: TrimmedOffsetContactBandOptions }
  | { kind: 'offsetContactTangent'; options: OffsetContactBandOptions }
  | { kind: 'offsetContactBand'; options: OffsetContactBandOptions }
  | { kind: 'sketchSnaps'; sketch: DirectSketch }
  | { kind: 'bodySnaps'; body: DirectBody }
  | { kind: 'faceSketch'; body: DirectBody; face: number }
  | { kind: 'bodyEdges'; body: DirectBody }
  | { kind: 'topology'; mesh: PolygonMesh }
  | { kind: 'curveDisplay'; curve: NurbsCurve }
  | { kind: 'profileDisplay'; profile: BrepProfile }
  | { kind: 'surfaceMesh'; item: SolidNurbsSurface }
  | { kind: 'surfaceBoundary'; a: NurbsSurface; b: NurbsSurface; options: SurfaceBoundaryOptions }
  | {
      kind: 'selfIntersection'
      model: NurbsBrep
      toleranceUv: number
      limits: FaceContactLimits
      maxSpans: number
      boundaryAudit?: import('../solidSelfIntersection').BoundaryAuditLimits
    }
  | { kind: 'faceContacts'; model: NurbsBrep; toleranceUv: number; limits: FaceContactLimits }
  | { kind: 'boundaryAgreement'; model: NurbsBrep; maxCells: number }
  | { kind: 'wholeWall'; options: WholeWallOptions }
  | { kind: 'materialWall'; options: MaterialWallOptions }
  | { kind: 'materialSegment' | 'materialChord'; options: MaterialOptions }
  | { kind: 'solidDistance'; options: SolidDistanceOptions }
  | { kind: 'shellDistance'; options: ShellDistanceOptions }
  | { kind: 'faceDistance'; options: FaceDistanceOptions }
  | { kind: 'surfaceDistance'; a: NurbsSurface; b: NurbsSurface; toleranceMm: number; maxCells: number }
  | { kind: 'curveDistance'; a: NurbsCurve; b: NurbsCurve; toleranceMm: number; maxCells: number }
  | { kind: 'measureVertices'; a: DirectBody; indexA: number; b: DirectBody; indexB: number }
  | { kind: 'manifoldMetrics'; mesh: PolygonMesh }
  | { kind: 'meshManifold'; objects: MeshManifoldObject[] }
  | { kind: 'meshRepair'; mesh: PolygonMesh }
  | {
      kind: 'meshTool'
      mesh: PolygonMesh
      request: import('../meshToolOptions').MeshToolRequest
      other?: PolygonMesh
    }
  | {
      kind: 'sceneSection'
      meshes: import('../sceneSection').SectionSource[]
      axis: 'x' | 'y' | 'z'
      at: number | null
    }
  | {
      kind: 'meshBoolean'
      a: PolygonMesh
      b: PolygonMesh
      operation: ManifoldBooleanOp
      options?: import('../geometry/manifoldAnalysis').ManifoldBooleanOptions
    }
  | { kind: 'meshImport'; fileName: string; input: Uint8Array; options: MeshImportOptions }
  | {
      kind: 'meshConvert'
      fileName: string
      input: Uint8Array
      target: import('../../exchange/meshFormats').MeshExportFormat
      options: MeshConvertOptions
    }
  | {
      kind: 'meshExport'
      mesh: MeshExportInput
      target: import('../../exchange/meshFormats').MeshExportFormat
      options: MeshExportOptions
    }
  | { kind: 'measureEdge'; body: DirectBody; edge: number; parameter: number }
  | { kind: 'displayMesh'; mesh: PolygonMesh; brep?: NurbsBrep; segments: number }
  | {
      kind: 'restoreDocument'
      text: string
      /** Snapshot text of the state the client holds: answer as a delta against it. */ base?: string
      /** Opening a file or draft: replay stored native histories instead of trusting their caches. */
      verifyNative?: true
    }
  | { kind: 'primitive'; document: DirectDocument; options: SolidPrimitiveOptions }
  | { kind: 'rushGraphImport'; document: DirectDocument; text: string; group?: string }
  | { kind: 'brepTool'; document: DirectDocument; options: SolidBrepToolOptions }
  | { kind: 'nurbsEdit'; document: DirectDocument; options: SolidNurbsEditOptions }
  | { kind: 'curveChainInspection'; document: DirectDocument; ids: string[]; maxPairs: number }
  | { kind: 'trimmedCurveOffset'; document: DirectDocument; options: TrimmedOffsetOptions }
  | { kind: 'curveOffset'; document: DirectDocument; options: SolidCurveOffsetOptions }
  | ({
      kind: 'pointEdit'
      document: DirectDocument | string | ResidentDocumentRef
      options: SolidPointEditOptions
    } & ResidentDocumentOptions)
  | { kind: 'sketchEdit'; document: DirectDocument; options: SolidSketchEditOptions }
  | { kind: 'boolean'; document: DirectDocument; options: SolidBooleanOptions }
  | ({
      kind: 'sceneEdit'
      document: DirectDocument | string | ResidentDocumentRef
      options: SolidSceneEditOptions
    } & ResidentDocumentOptions)
  | { kind: 'curveMatch'; args: Parameters<typeof matchSolidCurve> }
  | { kind: 'surfaceMatch'; args: Parameters<typeof matchSolidSurface> }
  | { kind: 'seamPrepare'; args: Parameters<typeof prepareSolidSurfaceSeams> }
  | { kind: 'surfaceBuild'; document: DirectDocument; options: SolidSurfaceBuildOptions }
  | { kind: 'nurbsRefit'; document: DirectDocument; options: SolidNurbsRefitOptions }
  | { kind: 'profileIntersections'; loops: NurbsCurve[][]; options: Required<ProfileIntersectionOptions> }
  | { kind: 'profilePrepare'; document: DirectDocument; ids: string[]; tolerance: number }
  | { kind: 'profileEdit'; document: DirectDocument; options: SolidProfileEditOptions }
  | { kind: 'partialAnnularPreview'; body: DirectBody; edge: number; radius: number }
  | { kind: 'bodyEdit'; document: DirectDocument; options: SolidBodyEditOptions }
  | { kind: 'fullRound'; document: DirectDocument; options: SolidFullRoundOptions }
  | { kind: 'revolve'; document: DirectDocument; options: SolidRevolveOptions }
  | { kind: 'extrusion'; document: DirectDocument; options: DirectExtrusionOptions }
  | {
      kind: 'main'
      meshes: MeshData[]
      selected: number
      hit: PickHit | null
      operation: MainOperation
      parameters: MainParameters
    }
  | { kind: 'cad'; document: DirectDocument; options: CadOptions }
  | { kind: 'inspect'; bodies: DirectBody[] }
  | { kind: 'meshContacts'; mesh: PolygonMesh; maxWork?: number; maxContacts?: number }
  | { kind: 'truss'; model: TrussInput }
  | { kind: 'trussField'; model: TrussInput; result: TrussResponse; markerMm: number }
  | { kind: 'trussScreening'; model: TrussInput; responses: TrussResponse[]; limits: AxialLimits }
  | { kind: 'printStrengthProfile'; profile: PrintStrengthProfile }
  | { kind: 'thermalStrength'; request: ThermalStrengthRequest }
  | { kind: 'solidStrength'; request: import('../solidStrength').SolidStrengthRequest }
  | { kind: 'solidLighten'; request: import('../solidLighten').SolidLightenRequest }
  | {
      kind: 'trussTopology'
      model: Omit<TrussModel, 'forcesN'>
      cases: TrussTopologyLoadCase[]
      options: TrussTopologyOptions
    }
  | { kind: 'structuralProfiles' }
  | { kind: 'bondedSolid'; inputJson: string }
  | { kind: 'structuralSections'; mesh: LatticeGraphMesh; axis: 'x' | 'y' | 'z'; stations: number[] }
  | { kind: 'latticeGraph'; mesh: LatticeGraphMesh; options: LighteningOptions }
  | { kind: 'periodicBand'; request: PeriodicBandRequest }
  | { kind: 'periodicStockIntersection'; request: PeriodicStockIntersectionRequest }
  | { kind: 'closedSsNetworkBoolean'; request: ClosedSsBooleanRequest }
  | { kind: 'isolatedSsContact'; request: IsolatedSsContactRequest }
  | { kind: 'frozenGraphBodyDisplay'; artifact: unknown; segments: number; options: FrozenGraphRestoreOptions }
  | { kind: 'frozenGraphBodyRestore'; artifact: unknown; options: FrozenGraphRestoreOptions }
  | {
      kind: 'sourceGraphG2Preview'
      sources: [NurbsSurface, NurbsSurface]
      width: NurbsCurve
      options: SourceGraphPreviewOptions
    }
  | {
      kind: 'g2RunoutSurface'
      source: NurbsSurface
      plane: NurbsSurface
      targetPcurve: NurbsCurve
      options: Parameters<typeof createG2RunoutSurface>[3]
    }
  | { kind: 'transaction'; document: DirectDocument; script: string }
  | { kind: 'drawingPdf'; sheets: DrawingSheet[] }
  | { kind: 'drawingSheets'; bodies: DirectBody[]; options: DrawingSheetOptions }
  | { kind: 'animationFrames'; document: DirectDocument; animation: AssemblyAnimation; fps: number }
  | { kind: 'animationSample'; document: DirectDocument; animation: AssemblyAnimation; time: number }
  | { kind: 'minkowski3d'; document: DirectDocument; options: SolidMinkowskiOptions }
/** Exhaustive registry: adding a typed job must also admit it at the worker boundary. */
const retainedJobs: Readonly<Record<RetainedCadJob['kind'], true>> = {
  directHistory: true,
  retainedFeature: true,
  stepPmi: true,
  surfaceBody: true,
  surfaceAudit: true,
  graphSnapshot: true,
  stepExport: true,
  stepImport: true,
  fullRoundExchange: true,
}
export const isRetainedCadJob = (job: MainSolidJob): job is RetainedCadJob => Object.hasOwn(retainedJobs, job.kind)

export const MAIN_SOLID_JOB_KINDS: Readonly<Record<MainSolidJob['kind'], true>> = {
  profileBridgeChords: true,
  expressionShellInspect: true,
  expressionShellRestore: true,
  sourceBodyRestore: true,
  offsetDeviation: true,
  surfaceDeviation: true,
  surfaceBlend: true,
  smoothBody: true,
  offsetContactQualification: true,
  offsetEnvelopeFit: true,
  offsetEnvelope: true,
  offsetContactTangent: true,
  offsetSourceBoundary: true,
  trimmedOffsetContactBand: true,
  offsetContactBand: true,
  wholeWall: true,
  materialWall: true,
  materialSegment: true,
  materialChord: true,
  solidDistance: true,
  selfIntersection: true,
  faceContacts: true,
  boundaryAgreement: true,
  shellDistance: true,
  faceDistance: true,
  surfaceDistance: true,
  curveDistance: true,
  sketchSnaps: true,
  bodySnaps: true,
  faceSketch: true,
  bodyEdges: true,
  topology: true,
  curveDisplay: true,
  profileDisplay: true,
  surfaceMesh: true,
  surfaceBoundary: true,
  measureVertices: true,
  manifoldMetrics: true,
  meshManifold: true,
  meshRepair: true,
  meshTool: true,
  sceneSection: true,
  meshBoolean: true,
  meshImport: true,
  meshConvert: true,
  meshExport: true,
  measureEdge: true,
  primitive: true,
  rushGraphImport: true,
  displayMesh: true,
  restoreDocument: true,
  brepTool: true,
  curveChainInspection: true,
  trimmedCurveOffset: true,
  curveOffset: true,
  nurbsEdit: true,
  pointEdit: true,
  sketchEdit: true,
  boolean: true,
  sceneEdit: true,
  curveMatch: true,
  surfaceMatch: true,
  seamPrepare: true,
  surfaceBuild: true,
  nurbsRefit: true,
  profileIntersections: true,
  profilePrepare: true,
  profileEdit: true,
  bodyEdit: true,
  ...retainedJobs,
  fullRound: true,
  partialAnnularPreview: true,
  revolve: true,
  extrusion: true,
  main: true,
  cad: true,
  inspect: true,
  meshContacts: true,
  truss: true,
  trussField: true,
  trussScreening: true,
  printStrengthProfile: true,
  thermalStrength: true,
  solidStrength: true,
  solidLighten: true,
  trussTopology: true,
  structuralProfiles: true,
  latticeGraph: true,
  structuralSections: true,
  bondedSolid: true,
  periodicBand: true,
  periodicStockIntersection: true,
  closedSsNetworkBoolean: true,
  isolatedSsContact: true,
  frozenGraphBodyDisplay: true,
  frozenGraphBodyRestore: true,
  sourceGraphG2Preview: true,
  g2RunoutSurface: true,
  transaction: true,
  drawingPdf: true,
  drawingSheets: true,
  animationFrames: true,
  animationSample: true,
  minkowski3d: true,
}
