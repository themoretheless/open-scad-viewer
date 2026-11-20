import type { ContactPreview, SelectedContactRequest, contactExpectation } from './selectedEdgeContactPreview'
import type { ArmRadius, SixArmRequest, SixArmPreview, SixArmBody, SixArmCheck } from './sixArmPreview'
import type {
  ClosedSsBooleanRequest,
  ClosedSsNetworkBooleanReport,
  closedSsNetworkBooleanExpectation,
} from './closedSsBoolean'
import type { IsolatedSsContactRequest, IsolatedSsContactReport } from './isolatedSsContact'
import type {
  PeriodicBandRequest,
  PeriodicBandReport,
  PeriodicStockIntersectionRequest,
  PeriodicStockIntersectionReport,
} from './periodicBand'
import type {
  FrozenGraphBody,
  FrozenGraphDisplay,
  FrozenGraphRestoreOptions,
  FrozenGraphExpectation,
} from './frozenGraphBody'
import type { OffsetDeviationOptions, OffsetDeviationReport } from './nurbsOffsetDeviation'
import { type SourceGraphPreview, type SourceGraphPreviewOptions } from './sourceGraphG2Preview'
import type { SolidMinkowskiOptions, SolidMinkowskiResult } from './solidMinkowski'
import { type createG2RunoutSurface } from './geometricG2'
import type { AssemblyFrameExport } from '../exchange/assemblyFrameExport'
import type { AssemblyAnimation } from '../app/assemblyAnimation'
import type { DrawingSheetOptions, DrawingSheet } from '../app/drawingSheets'
import { isBoundaryConnectivity } from './structuralSectionsValidation'
export { isBoundaryConnectivity }
import {
  profileBridgeChordExpectation,
  type ProfileBridgeChordOptions,
  type ProfileBridgeChordReport,
} from './nurbsProfileBridgeChords'
import {
  expressionInspectionExpectation,
  type ExpressionInspectionOptions,
  type ExpressionInspectionResult,
} from './expressionShellInspection'
import { expressionShellExpectation, type ExpressionShellOptions, type ExpressionShellResult } from './expressionShell'
import { sourceBodyExpectation, type SourceBodyOptions, type SourceBodyResult } from './sourceBody'
import {
  type OffsetContactQualificationOptions,
  type OffsetContactQualification,
  type ContactQualificationExpectation,
} from './nurbsOffsetContactQualification'
import {
  type OffsetEnvelopeFitOptions,
  type OffsetEnvelopeFit,
  type EnvelopeFitExpectation,
} from './nurbsOffsetEnvelopeFit'
import type {
  OffsetContactBandOptions,
  OffsetContactBand,
  TrimmedOffsetContactBandOptions,
  TrimmedOffsetContactBand,
  OffsetSourceBoundaryOptions,
  OffsetSourceBoundary,
  OffsetContactTangent,
  OffsetEnvelopeOptions,
  OffsetEnvelope,
} from './nurbsSurfaceOffset'
import { wholeWallExpectation, type WholeWallOptions, type WholeWallResult } from './solidWholeWall'
import { materialWallExpectation, type MaterialWallOptions, type MaterialWallResult } from './solidMaterialWall'
import {
  materialExpectation,
  type MaterialOptions,
  type MaterialSegment,
  type MaterialChord,
} from './solidMaterialVolume'
import type { prepareSolidCircularRim } from './solidExactCircularRim'
import type { CircularRimWallOptions } from './geometry/brep'
import type { solidAuditCircularRim, solidAuditCircularRimSeams, solidAuditCircularRimWall, solidCircularRimG2Preview, solidPartialAnnularPreview } from './solidPartialAnnularPreview'
import { type ProfileIntersectionReport, type ProfileIntersectionOptions } from './geometry/profileIntersections'
import type { TrimmedOffsetOptions, offsetTrimmedSolidCurve } from './solidTrimmedCurveOffset'
import { solidDistanceExpectation, type SolidDistanceOptions, type SolidDistanceResult } from './solidDistance'
import { selfIntersectionExpectation, type SelfIntersection } from './solidSelfIntersection'
import { faceContactExpectation, type FaceContacts, type FaceContactLimits } from './solidFaceContacts'
import { boundaryExpectation, type BoundaryAgreement } from './solidBoundaryAgreement'
import type { SnapGeometry } from '../app/modelingSnaps'
import type { prepareSolidFaceSketch } from './solidFaceSketch'
import type { solidBodyEdges } from './solidBodyEdges'
import type { solidTopology } from '../app/directSolidTools'
import type { NurbsCurve, NurbsCurveDistance } from './nurbsCurve'
import type { BrepProfile } from './geometry/brepProfile'
import type { SolidNurbsSurface } from './solidNurbs'
import type { SurfaceBoundaryOptions, SurfaceBoundaryReport } from './solidSurfaceDiagnostics'
import type { NurbsSurface, NurbsSurfaceDistance } from './nurbsSurface'
import type {
  PointMeasurement,
  CurveMeasurement,
  FaceDistanceOptions,
  FaceDistanceResult,
  ShellDistanceOptions,
  ShellDistanceResult,
} from './solidMeasurements'
import type { SolidPrimitiveOptions } from './solidPrimitive'
import type { DisplayMesh } from './solidDisplayCache'
import type { NurbsBrep } from './geometry/brep'
import type { SolidBrepToolOptions, SolidBrepToolResult } from './solidBrepTool'
import type { SolidNurbsEditOptions } from './solidNurbsEdit'
import type { SolidCurveOffsetOptions, offsetSolidCurve } from './solidCurveOffset'
import type { SolidPointEditOptions } from './solidPointEdit'
import type { SolidSketchEditOptions } from './solidSketchEdit'
import type { SolidBooleanOptions, SolidBooleanResult } from './solidBoolean'
import type { SolidSceneEditOptions } from './solidSceneEdit'
import type { matchSolidCurve } from './solidCurveMatching'
import type { matchSolidSurface, prepareSolidSurfaceSeams } from './solidSurfaceMatching'
import type { SolidSurfaceBuildOptions, buildSolidSurface } from './solidSurfaceConstruction'
import type { SolidNurbsRefitOptions, refitSolidNurbs } from './solidCurveReduction'
import type { prepareSolidProfile } from './solidProfilePreparation'
import type { SolidProfileEditOptions } from './solidProfileEdit'
import type { SolidBodyEditOptions } from './solidBodyEdit'
import type { SolidFullRoundOptions } from './solidFullRound'
import type { SolidRevolveOptions } from './solidRevolve'
import type { DirectExtrusionOptions } from '../app/directExtrusion'
import type { inspectSolidIntersections } from './solidDiagnostics'
import type { PolygonMesh } from './geometry/polygon'
import type { KernelManifoldMetrics } from './geometry/manifoldAnalysis'
import { type BondedSolidResult } from './bondedSolidProtocol'
import type { StructuralSections } from './structuralSections'
import type { MeshData } from '../core/mesh'
import type { MeshBooleanResult, MeshRepairResult } from './meshEditing'
import type { MeshManifoldEntry, MeshManifoldObject } from './meshManifoldDefects'
import type { ManifoldBooleanOp } from './geometry/manifoldAnalysis'
import type { ImportedMesh, MeshImportOptions, MeshImportRepairMode } from '../exchange/meshImport'
import type {
  MeshConvertOptions,
  MeshConvertResult,
  MeshExportArtifact,
  MeshExportInput,
  MeshExportOptions,
} from '../exchange/meshConvert'
import type { CadOptions } from './cadWorkbench'
import type { CadPairReport } from './cadInspection'
import type { DirectBody, DirectSketch, DirectDocument } from '../app/directModeling'
import type { MainOperation, MainParameters } from '../app/mainModeling'
import type { PickHit } from '../render/rendererContracts'
import type {
  TrussInput,
  TrussModel,
  TrussResponse,
  TrussTopologyLoadCase,
  TrussTopologyOptions,
  TrussTopologyResponse,
} from './trussAnalysis'
import type { StructuralProfileProperties } from './structuralProfiles'
import type {
  AxialLimits,
  AxialScreeningRow,
  PrintStrengthProfile,
  ThermalStrengthRequest,
  ThermalStrengthResult,
  ValidatedPrintProfile,
} from './trussScreening'
import { type LatticeGraphMesh, type NominalLatticeGraph } from '../fabrication/latticeGraphProtocol'
import type { LighteningOptions } from './solidLightening'
import { arrayOf } from './mainSolidProtocol/mainSolidExpectation'
export { mainSolidExpectation } from './mainSolidProtocol/mainSolidExpectation'
export { mainSolidResult } from './mainSolidProtocol/mainSolidResult'

export type MainSolidJob =
  | { kind: 'offsetDeviation'; options: OffsetDeviationOptions }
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
      boundaryAudit?: import('./solidSelfIntersection').BoundaryAuditLimits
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
      kind: 'meshBoolean'
      a: PolygonMesh
      b: PolygonMesh
      operation: ManifoldBooleanOp
      options?: import('./geometry/manifoldAnalysis').ManifoldBooleanOptions
    }
  | { kind: 'meshImport'; fileName: string; input: Uint8Array; options: MeshImportOptions }
  | {
      kind: 'meshConvert'
      fileName: string
      input: Uint8Array
      target: import('../exchange/meshFormats').MeshExportFormat
      options: MeshConvertOptions
    }
  | {
      kind: 'meshExport'
      mesh: MeshExportInput
      target: import('../exchange/meshFormats').MeshExportFormat
      options: MeshExportOptions
    }
  | { kind: 'measureEdge'; body: DirectBody; edge: number; parameter: number }
  | { kind: 'displayMesh'; mesh: PolygonMesh; brep?: NurbsBrep; segments: number }
  | { kind: 'displayMeshBatch'; items: { mesh: PolygonMesh; brep?: NurbsBrep; segments: number }[] }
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
  | { kind: 'boolean'; document: DirectDocument; options: SolidBooleanOptions; delta?: true }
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
  | { kind: 'circularRimG2Preview'; body: DirectBody; edges: number[]; setback: number }
  | { kind: 'circularRimAudit'; body: DirectBody; edges: number[]; setback: number }
  | { kind: 'circularRimSeamAudit'; body: DirectBody; edges: number[]; setback: number }
  | { kind: 'circularRimApplication'; body: DirectBody; edges: number[]; setback: number; options: CircularRimWallOptions }
  | { kind: 'circularRimWallAudit'; body: DirectBody; edges: number[]; setback: number; options: CircularRimWallOptions }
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
  | { kind: 'sixArmPreview'; request: SixArmRequest }
  | { kind: 'sixArmCheck'; model: SixArmBody['model']; edgeIds: string[] }
  | { kind: 'sixArmBody'; request: SixArmRequest }
  | { kind: 'isolatedSsContact'; request: IsolatedSsContactRequest }
  | { kind: 'frozenGraphBodyDisplay'; artifact: unknown; segments: number; options: FrozenGraphRestoreOptions }
  | { kind: 'selectedContactPreview'; request: SelectedContactRequest }
  | { kind: 'frozenGraphBodyRestore'; artifact: unknown; options: FrozenGraphRestoreOptions }
  | { kind: 'frozenGraphBodyExportStep'; artifact: unknown; options: FrozenGraphRestoreOptions }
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
  | { kind: 'minkowski3d'; document: DirectDocument; options: SolidMinkowskiOptions; delta?: true }
/** Exhaustive registry: adding a typed job must also admit it at the worker boundary. */
export const MAIN_SOLID_JOB_KINDS: Readonly<Record<MainSolidJob['kind'], true>> = {
  profileBridgeChords: true,
  expressionShellInspect: true,
  expressionShellRestore: true,
  sourceBodyRestore: true,
  offsetDeviation: true,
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
  meshBoolean: true,
  meshImport: true,
  meshConvert: true,
  meshExport: true,
  measureEdge: true,
  primitive: true,
  rushGraphImport: true,
  displayMesh: true,
  displayMeshBatch: true,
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
  fullRound: true,
  partialAnnularPreview: true,
  circularRimG2Preview: true,
  circularRimAudit: true,
  circularRimSeamAudit: true,
  circularRimApplication: true,
  circularRimWallAudit: true,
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
  frozenGraphBodyExportStep: true,
  sixArmPreview: true,
  sixArmCheck: true,
  sixArmBody: true,
  selectedContactPreview: true,
  sourceGraphG2Preview: true,
  g2RunoutSurface: true,
  transaction: true,
  drawingPdf: true,
  drawingSheets: true,
  animationFrames: true,
  animationSample: true,
  minkowski3d: true,
}
export interface MainSolidResults {
  closedSsNetworkBoolean: ClosedSsNetworkBooleanReport
  isolatedSsContact: IsolatedSsContactReport
  periodicBand: PeriodicBandReport
  periodicStockIntersection: PeriodicStockIntersectionReport
  frozenGraphBodyDisplay: FrozenGraphDisplay
  frozenGraphBodyRestore: FrozenGraphBody
  frozenGraphBodyExportStep: string
  sixArmPreview: SixArmPreview
  sixArmCheck: SixArmCheck
  sixArmBody: SixArmBody
  selectedContactPreview: ContactPreview
  sourceGraphG2Preview: SourceGraphPreview
  offsetDeviation: OffsetDeviationReport
  profileBridgeChords: ProfileBridgeChordReport
  expressionShellInspect: ExpressionInspectionResult
  expressionShellRestore: ExpressionShellResult
  sourceBodyRestore: SourceBodyResult
  offsetContactQualification: OffsetContactQualification
  offsetEnvelopeFit: OffsetEnvelopeFit
  offsetEnvelope: OffsetEnvelope
  offsetContactTangent: OffsetContactTangent
  offsetSourceBoundary: OffsetSourceBoundary
  trimmedOffsetContactBand: TrimmedOffsetContactBand
  offsetContactBand: OffsetContactBand
  wholeWall: WholeWallResult
  materialWall: MaterialWallResult
  materialSegment: MaterialSegment
  materialChord: MaterialChord
  partialAnnularPreview: ReturnType<typeof solidPartialAnnularPreview>
  circularRimG2Preview: ReturnType<typeof solidCircularRimG2Preview>
  circularRimAudit: ReturnType<typeof solidAuditCircularRim>
  circularRimSeamAudit: Awaited<ReturnType<typeof solidAuditCircularRimSeams>>
  circularRimApplication: Awaited<ReturnType<typeof prepareSolidCircularRim>>
  circularRimWallAudit: ReturnType<typeof solidAuditCircularRimWall>
  profileIntersections: ProfileIntersectionReport
  trimmedCurveOffset: ReturnType<typeof offsetTrimmedSolidCurve>
  curveChainInspection: import('./curveOffsetDiagnostics').CurveOffsetDiagnostics
  solidDistance: SolidDistanceResult
  selfIntersection: SelfIntersection
  faceContacts: FaceContacts
  boundaryAgreement: BoundaryAgreement
  shellDistance: ShellDistanceResult
  faceDistance: FaceDistanceResult
  surfaceDistance: NurbsSurfaceDistance
  curveDistance: NurbsCurveDistance
  sketchSnaps: SnapGeometry
  bodySnaps: SnapGeometry
  faceSketch: ReturnType<typeof prepareSolidFaceSketch>
  bodyEdges: ReturnType<typeof solidBodyEdges>
  topology: ReturnType<typeof solidTopology>
  curveDisplay: number[][]
  profileDisplay: [number, number][][]
  surfaceMesh: PolygonMesh
  surfaceBoundary: SurfaceBoundaryReport
  measureVertices: PointMeasurement
  manifoldMetrics: KernelManifoldMetrics
  meshManifold: MeshManifoldEntry[]
  meshRepair: MeshRepairResult
  meshBoolean: MeshBooleanResult
  meshImport: ImportedMesh
  meshConvert: MeshConvertResult
  meshExport: MeshExportArtifact
  measureEdge: CurveMeasurement
  primitive: DirectDocument
  rushGraphImport: DirectDocument
  displayMesh: DisplayMesh
  displayMeshBatch: (DisplayMesh | null)[]
  restoreDocument: DirectDocument
  brepTool: SolidBrepToolResult
  nurbsEdit: DirectDocument
  curveOffset: ReturnType<typeof offsetSolidCurve>
  pointEdit: DirectDocument
  sketchEdit: DirectDocument
  boolean: SolidBooleanResult
  sceneEdit: DirectDocument
  curveMatch: ReturnType<typeof matchSolidCurve>
  surfaceMatch: ReturnType<typeof matchSolidSurface>
  seamPrepare: ReturnType<typeof prepareSolidSurfaceSeams>
  surfaceBuild: ReturnType<typeof buildSolidSurface>
  nurbsRefit: ReturnType<typeof refitSolidNurbs>
  profilePrepare: ReturnType<typeof prepareSolidProfile>
  profileEdit: DirectDocument
  bodyEdit: DirectDocument
  fullRound: DirectDocument
  revolve: DirectDocument
  extrusion: DirectDocument
  meshContacts: ReturnType<typeof inspectSolidIntersections>
  bondedSolid: BondedSolidResult
  main: DirectDocument
  cad: DirectDocument
  inspect: CadPairReport[]
  truss: TrussResponse
  trussField: MeshData[]
  trussScreening: AxialScreeningRow[]
  printStrengthProfile: ValidatedPrintProfile
  thermalStrength: ThermalStrengthResult
  trussTopology: TrussTopologyResponse
  structuralProfiles: StructuralProfileProperties[]
  latticeGraph: NominalLatticeGraph
  structuralSections: StructuralSections
  minkowski3d: SolidMinkowskiResult
  g2RunoutSurface: ReturnType<typeof createG2RunoutSurface>
  animationFrames: AssemblyFrameExport
  drawingPdf: Uint8Array
  animationSample: { document: DirectDocument; camera: { yaw: number; pitch: number } }
  drawingSheets: DrawingSheet[]
  transaction: DirectDocument
}
/** Names the base document a worker retained under `retainAs` in an earlier request. */
export interface ResidentDocumentRef {
  resident: string
}
/** Drag edits send their base document once (`retainAs`), refer to it afterwards and may ask
 * for the answer as a `DirectDocumentDelta` against it instead of a whole document. */
export interface ResidentDocumentOptions {
  retainAs?: string
  delta?: true
}
export const isResidentDocumentRef = (value: unknown): value is ResidentDocumentRef =>
  !!value &&
  typeof value === 'object' &&
  typeof (value as { resident?: unknown }).resident === 'string' &&
  (value as { version?: unknown }).version === undefined
export type MainSolidRequest = { version: 1; id: number; job: MainSolidJob; traceTiming?: boolean }
export type MainSolidResponse = {
  version: 1
  id: number
  kind: MainSolidJob['kind']
  timing?: { warmupMs: number; executeMs: number; prepareMs: number; scenePhases?: Record<string, number> }
} & (
  | { ok: true; result: MainSolidResults[keyof MainSolidResults] }
  | { ok: false; error: { name: string; message: string; code?: string; field?: string; target?: string[] } }
)
export interface MainSolidProgress {
  phase: string
  completed: number
  total: number
}
export type MainSolidProgressMessage = {
  version: 1
  id: number
  kind: MainSolidJob['kind']
  progress: MainSolidProgress
}

export const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
/** Mesh buffers arrive as typed views after the worker transfer; plain arrays from JSON. */
export const isNumericSequence = (v: unknown): v is ArrayLike<number> =>
  Array.isArray(v) || (ArrayBuffer.isView(v) && !(v instanceof DataView))
export const vector = (v: unknown) => arrayOf(v, 3, finite)

export type MainSolidExpectation =
  | { kind: 'offsetDeviation'; options: Pick<OffsetDeviationOptions, 'tolerance' | 'maxCells'> }
  | ({ kind: 'profileBridgeChords' } & ReturnType<typeof profileBridgeChordExpectation>)
  | ({ kind: 'expressionShellInspect' } & ReturnType<typeof expressionInspectionExpectation>)
  | ({ kind: 'expressionShellRestore' } & ReturnType<typeof expressionShellExpectation>)
  | ({ kind: 'sourceBodyRestore' } & ReturnType<typeof sourceBodyExpectation>)
  | ({ kind: 'offsetContactQualification' } & ContactQualificationExpectation)
  | ({ kind: 'offsetEnvelopeFit' } & EnvelopeFitExpectation)
  | {
      kind: 'offsetEnvelope'
      tangent: Extract<MainSolidExpectation, { kind: 'offsetContactTangent' }>
      radiusMm: number
      maxCells: number
    }
  | {
      kind: 'offsetContactBand'
      fixedAxis: 0 | 1
      domains: [[[number, number], [number, number]], [[number, number], [number, number]]]
    }
  | {
      kind: 'offsetContactTangent'
      fixedAxis: 0 | 1
      domains: [[[number, number], [number, number]], [[number, number], [number, number]]]
    }
  | {
      kind: 'trimmedOffsetContactBand'
      fixedAxis: 0 | 1
      domains: [[[number, number], [number, number]], [[number, number], [number, number]]]
      maxPairs: number
      maxCells: number
      maxDomainCells: number
      loopCounts: [number, number]
    }
  | {
      kind: 'offsetSourceBoundary'
      trim: {
        kind: 'trimmedOffsetContactBand'
        fixedAxis: 0 | 1
        domains: [[[number, number], [number, number]], [[number, number], [number, number]]]
        maxPairs: number
        maxCells: number
        maxDomainCells: number
        loopCounts: [number, number]
      }
      addresses: [number, number, number][]
      toleranceMm: number
      maxExactWork: number
      maxAgreementCells: number
    }
  | { kind: 'partialAnnularPreview'; id: string; bodyIdentity: string | undefined }
  | { kind: 'circularRimG2Preview'; id: string; bodyIdentity: string | undefined }
  | { kind: 'circularRimAudit'; id: string; bodyIdentity: string | undefined }
  | { kind: 'circularRimSeamAudit'; id: string; bodyIdentity: string | undefined }
  | { kind: 'circularRimApplication'; id: string; bodyIdentity: string | undefined; edgeIds: (string | undefined)[]; setback: number }
  | { kind: 'circularRimWallAudit'; id: string; bodyIdentity: string | undefined; maxSineSquared: number }
  | {
      kind: 'trimmedCurveOffset'
      createdId: string
      fillRule: 'nonzero' | 'evenodd'
      toleranceMm: number
      intersectionToleranceMm: number
    }
  | { kind: 'displayMesh'; triangles: number }
  | { kind: 'displayMeshBatch'; triangles: number[] }
  | ({ kind: 'wholeWall' } & ReturnType<typeof wholeWallExpectation>)
  | ({ kind: 'materialWall' } & ReturnType<typeof materialWallExpectation>)
  | ({ kind: 'materialSegment' | 'materialChord' } & ReturnType<typeof materialExpectation>)
  | ({ kind: 'solidDistance' } & ReturnType<typeof solidDistanceExpectation>)
  | ({ kind: 'selfIntersection' } & ReturnType<typeof selfIntersectionExpectation>)
  | ({ kind: 'faceContacts' } & ReturnType<typeof faceContactExpectation>)
  | ({ kind: 'boundaryAgreement' } & ReturnType<typeof boundaryExpectation>)
  | {
      kind: 'shellDistance'
      domains: [number, number][][][]
      toleranceMm: number
      toleranceUv: number
      maxCells: number
      maxDomainCells: number
    }
  | {
      kind: 'faceDistance'
      domains: [number, number][][]
      toleranceMm: number
      toleranceUv: number
      maxCells: number
      maxDomainCells: number
    }
  | { kind: 'surfaceDistance'; domains: [number, number][][]; toleranceMm: number; maxCells: number }
  | { kind: 'curveDistance'; dimension: number; domains: [number, number][]; toleranceMm: number; maxCells: number }
  | { kind: 'sketchSnaps'; maxPoints: number; maxSegments: number; maxCircles: number }
  | { kind: 'bodySnaps'; maxPoints: number; maxSegments: number }
  | { kind: 'bodyEdges'; vertices: number; edges: number; exact: boolean }
  | { kind: 'topology'; vertices: number; triangles: number }
  | { kind: 'curveChainInspection'; segments: number; maxPairs: number }
  | { kind: 'curveDisplay'; dimension: number }
  | { kind: 'profileDisplay'; counts: number[] }
  | { kind: 'profileIntersections'; loops: NurbsCurve[][]; options: Required<ProfileIntersectionOptions> }
  | { kind: 'profilePrepare'; chainSegments?: number[] }
  | { kind: 'surfaceMesh'; u: number; v: number }
  | { kind: 'surfaceBoundary'; samples: number }
  | { kind: 'brepTool'; id: string; operation: 'mass' | 'mesh' | 'display' }
  | { kind: 'meshContacts'; triangles: number; maxWork: number; maxContacts: number }
  | { kind: 'meshManifold'; objects: { id: string; vertices: number; triangles: number }[] }
  | { kind: 'meshRepair'; vertices: number; triangles: number }
  | {
      kind: 'meshBoolean'
      operation: ManifoldBooleanOp
      weldEpsilonMm: number
      relativeTolerance: number
      vertices: [number, number]
      triangles: [number, number]
    }
  | { kind: 'meshImport'; repair: MeshImportRepairMode }
  | {
      kind: 'meshConvert'
      fileName: string
      byteLength: number
      target: import('../exchange/meshFormats').MeshExportFormat
      repair: MeshImportRepairMode
    }
  | {
      kind: 'meshExport'
      target: import('../exchange/meshFormats').MeshExportFormat
      vertices: number
      triangles: number
    }
  | { kind: 'truss'; nodes: number; members: number }
  | { kind: 'trussField'; members: number }
  | { kind: 'trussScreening'; members: number; responses: number }
  | { kind: 'printStrengthProfile'; profile: PrintStrengthProfile }
  | { kind: 'trussTopology'; nodes: number; members: number; cases: number }
  | { kind: 'structuralSections'; axis: 'x' | 'y' | 'z'; stations: number[] }
  | { kind: 'bondedSolid'; nodes: number; tets: number; bonds: number }
  | {
      kind: Exclude<
        MainSolidJob['kind'],
        | 'offsetDeviation'
        | 'periodicBand'
        | 'periodicStockIntersection'
        | 'closedSsNetworkBoolean'
        | 'frozenGraphBodyDisplay'
        | 'frozenGraphBodyRestore'
        | 'sixArmPreview'
        | 'sixArmCheck'
        | 'sixArmBody'
        | 'selectedContactPreview'
        | 'sourceGraphG2Preview'
        | 'profileBridgeChords'
        | 'expressionShellInspect'
        | 'expressionShellRestore'
        | 'minkowski3d'
        | 'g2RunoutSurface'
        | 'surfaceBuild'
        | 'sourceBodyRestore'
        | 'offsetContactQualification'
        | 'offsetEnvelopeFit'
        | 'offsetEnvelope'
        | 'offsetContactTangent'
        | 'offsetSourceBoundary'
        | 'trimmedOffsetContactBand'
        | 'offsetContactBand'
        | 'wholeWall'
        | 'materialWall'
        | 'materialSegment'
        | 'materialChord'
        | 'trimmedCurveOffset'
        | 'curveChainInspection'
        | 'solidDistance'
        | 'selfIntersection'
        | 'faceContacts'
        | 'boundaryAgreement'
        | 'shellDistance'
        | 'faceDistance'
        | 'surfaceDistance'
        | 'curveDistance'
        | 'sketchSnaps'
        | 'bodySnaps'
        | 'bodyEdges'
        | 'topology'
        | 'curveDisplay'
        | 'profileDisplay'
        | 'surfaceMesh'
        | 'surfaceBoundary'
        | 'displayMesh'
        | 'displayMeshBatch'
        | 'brepTool'
        | 'truss'
        | 'trussField'
        | 'trussScreening'
        | 'printStrengthProfile'
        | 'trussTopology'
        | 'structuralSections'
        | 'bondedSolid'
        | 'meshContacts'
        | 'meshManifold'
        | 'meshRepair'
        | 'meshBoolean'
        | 'meshImport'
        | 'meshConvert'
        | 'meshExport'
        | 'profilePrepare'
        | 'profileIntersections'
        | 'partialAnnularPreview'
        | 'circularRimG2Preview'
        | 'circularRimAudit'
        | 'circularRimSeamAudit'
        | 'circularRimWallAudit'
        | 'circularRimApplication'
      >
    }
  | {
      kind: 'minkowski3d'
      createdId: string
      bodyIds: string[]
      sourceSizes: [number, number][]
      sourceKinds: ('brep' | 'mesh')[]
    }
  | { kind: 'periodicBand'; sourceKey: string }
  | { kind: 'periodicStockIntersection'; sourceKey: string }
  | ({ kind: 'closedSsNetworkBoolean' } & ReturnType<typeof closedSsNetworkBooleanExpectation>)
  | { kind: 'frozenGraphBodyDisplay'; expected: FrozenGraphExpectation; segments: number }
  | { kind: 'frozenGraphBodyRestore'; expected: FrozenGraphExpectation }
  | { kind: 'sixArmPreview'; arms: ArmRadius[] }
  | { kind: 'sixArmCheck'; edgeIds: string[] }
  | { kind: 'sixArmBody'; arms: ArmRadius[] }
  | { kind: 'selectedContactPreview'; expected: ReturnType<typeof contactExpectation> }
  | { kind: 'sourceGraphG2Preview'; options: SourceGraphPreviewOptions & { maxWork: number } }
  | {
      kind: 'g2RunoutSurface'
      maxCells: number
      maxExactWork: number
      maxPatches: number
      tolerances: [number, number, number]
    }
  | { kind: 'surfaceBuild'; runoutId?: string }
