import type { SurfaceEvidence } from '../surfaceInspection'
import type { FullRoundExchange, GraphSnapshot } from '../retainedCad'
import type { ClosedSsNetworkBooleanReport } from '../closedSsBoolean'
import type { IsolatedSsContactReport } from '../isolatedSsContact'
import type { PeriodicBandReport, PeriodicStockIntersectionReport } from '../periodicBand'
import type { FrozenGraphBody, FrozenGraphDisplay } from '../frozenGraphBody'
import type { OffsetDeviationReport } from '../nurbsOffsetDeviation'
import type { SurfaceDeviation } from '../surfaceDeviation'
import type { SurfaceBlend } from '../surfaceBlend'
import type { SmoothBody } from '../smoothBody'
import type { SourceGraphPreview } from '../sourceGraphG2Preview'
import type { SolidMinkowskiResult } from '../solidMinkowski'
import type { createG2RunoutSurface } from '../geometricG2'
import type { AssemblyFrameExport } from '../../exchange/assemblyFrameExport'
import type { DrawingSheet } from '../../app/drawingSheets'
import type { ProfileBridgeChordReport } from '../nurbsProfileBridgeChords'
import type { ExpressionInspectionResult } from '../expressionShellInspection'
import type { ExpressionShellResult } from '../expressionShell'
import type { SourceBodyResult } from '../sourceBody'
import type { OffsetContactQualification } from '../nurbsOffsetContactQualification'
import type { OffsetEnvelopeFit } from '../nurbsOffsetEnvelopeFit'
import type {
  OffsetContactBand,
  TrimmedOffsetContactBand,
  OffsetSourceBoundary,
  OffsetContactTangent,
  OffsetEnvelope,
} from '../nurbsSurfaceOffset'
import type { WholeWallResult } from '../solidWholeWall'
import type { MaterialWallResult } from '../solidMaterialWall'
import type { MaterialSegment, MaterialChord } from '../solidMaterialVolume'
import type { solidPartialAnnularPreview } from '../solidPartialAnnularPreview'
import type { ProfileIntersectionReport } from '../geometry/profileIntersections'
import type { offsetTrimmedSolidCurve } from '../solidTrimmedCurveOffset'
import type { SolidDistanceResult } from '../solidDistance'
import type { SelfIntersection } from '../solidSelfIntersection'
import type { FaceContacts } from '../solidFaceContacts'
import type { BoundaryAgreement } from '../solidBoundaryAgreement'
import type { SnapGeometry } from '../../app/modelingSnaps'
import type { prepareSolidFaceSketch } from '../solidFaceSketch'
import type { solidBodyEdges } from '../solidBodyEdges'
import type { solidTopology } from '../../app/directSolidTools'
import type { NurbsCurveDistance } from '../nurbsCurve'
import type { SurfaceBoundaryReport } from '../solidSurfaceDiagnostics'
import type { NurbsSurfaceDistance } from '../nurbsSurface'
import type { PointMeasurement, CurveMeasurement, FaceDistanceResult, ShellDistanceResult } from '../solidMeasurements'
import type { DisplayMesh } from '../solidDisplayCache'
import type { SolidBrepToolResult } from '../solidBrepTool'
import type { offsetSolidCurve } from '../solidCurveOffset'
import type { SolidBooleanResult } from '../solidBoolean'
import type { matchSolidCurve } from '../solidCurveMatching'
import type { matchSolidSurface, prepareSolidSurfaceSeams } from '../solidSurfaceMatching'
import type { buildSolidSurface } from '../solidSurfaceConstruction'
import type { refitSolidNurbs } from '../solidCurveReduction'
import type { prepareSolidProfile } from '../solidProfilePreparation'
import type { inspectSolidIntersections } from '../solidDiagnostics'
import type { PolygonMesh } from '../geometry/polygon'
import type { KernelManifoldMetrics } from '../geometry/manifoldAnalysis'
import type { BondedSolidResult } from '../bondedSolidProtocol'
import type { StructuralSections } from '../structuralSections'
import type { MeshData } from '../../core/mesh'
import type { MeshBooleanResult, MeshRepairResult } from '../meshEditing'
import type { MeshManifoldEntry } from '../meshManifoldDefects'
import type { ImportedMesh } from '../../exchange/meshImport'
import type { MeshConvertResult, MeshExportArtifact } from '../../exchange/meshConvert'
import type { CadPairReport } from '../cadInspection'
import type { DirectDocument } from '../../app/directModeling'
import type { TrussResponse, TrussTopologyResponse } from '../trussAnalysis'
import type { StructuralProfileProperties } from '../structuralProfiles'
import type { AxialScreeningRow, ThermalStrengthResult, ValidatedPrintProfile } from '../trussScreening'
import type { NominalLatticeGraph } from '../../fabrication/latticeGraphProtocol'

export interface MainSolidResults {
  directHistory: import('../directEditPreview').DirectEditPreview
  retainedFeature: import('../retainedFeature').RetainedFeaturePreview
  stepPmi: import('../stepPmiDrawing').StepPmiReply
  surfaceBody: import('../surfaceBodyPreview').SurfaceBodyPreview
  surfaceAudit: SurfaceEvidence
  graphSnapshot: GraphSnapshot
  fullRoundExchange: FullRoundExchange
  stepExport: { text: string }
  stepImport: import('../solidStepImport').SolidStepImport
  closedSsNetworkBoolean: ClosedSsNetworkBooleanReport
  isolatedSsContact: IsolatedSsContactReport
  periodicBand: PeriodicBandReport
  periodicStockIntersection: PeriodicStockIntersectionReport
  frozenGraphBodyDisplay: FrozenGraphDisplay
  frozenGraphBodyRestore: FrozenGraphBody
  sourceGraphG2Preview: SourceGraphPreview
  offsetDeviation: OffsetDeviationReport
  surfaceDeviation: SurfaceDeviation
  surfaceBlend: SurfaceBlend
  smoothBody: SmoothBody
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
  profileIntersections: ProfileIntersectionReport
  trimmedCurveOffset: ReturnType<typeof offsetTrimmedSolidCurve>
  curveChainInspection: import('../curveOffsetDiagnostics').CurveOffsetDiagnostics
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
  meshTool: import('../meshToolOptions').MeshToolResult
  sceneSection: import('../sceneSection').SceneSection
  meshBoolean: MeshBooleanResult
  meshImport: ImportedMesh
  meshConvert: MeshConvertResult
  meshExport: MeshExportArtifact
  measureEdge: CurveMeasurement
  primitive: DirectDocument
  rushGraphImport: DirectDocument
  displayMesh: DisplayMesh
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
  solidStrength: import('../solidStrength').SolidStrengthResult
  solidLighten: import('../solidLighten').SolidLightenResult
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
