import type { SurfaceInspection } from '../surfaceInspection'
import type { GraphOperation } from '../retainedCad'
import type { closedSsNetworkBooleanExpectation } from '../closedSsBoolean'
import type { FrozenGraphExpectation } from '../frozenGraphBody'
import type { OffsetDeviationOptions } from '../nurbsOffsetDeviation'
import type { SourceGraphPreviewOptions } from '../sourceGraphG2Preview'
import type { profileBridgeChordExpectation } from '../nurbsProfileBridgeChords'
import type { expressionInspectionExpectation } from '../expressionShellInspection'
import type { expressionShellExpectation } from '../expressionShell'
import type { sourceBodyExpectation } from '../sourceBody'
import type { ContactQualificationExpectation } from '../nurbsOffsetContactQualification'
import type { EnvelopeFitExpectation } from '../nurbsOffsetEnvelopeFit'
import type { wholeWallExpectation } from '../solidWholeWall'
import type { materialWallExpectation } from '../solidMaterialWall'
import type { materialExpectation } from '../solidMaterialVolume'
import type { ProfileIntersectionOptions } from '../geometry/profileIntersections'
import type { solidDistanceExpectation } from '../solidDistance'
import type { selfIntersectionExpectation } from '../solidSelfIntersection'
import type { faceContactExpectation } from '../solidFaceContacts'
import type { boundaryExpectation } from '../solidBoundaryAgreement'
import type { NurbsCurve } from '../nurbsCurve'
import type { ManifoldBooleanOp } from '../geometry/manifoldAnalysis'
import type { MeshImportRepairMode } from '../../exchange/meshImport'
import type { PrintStrengthProfile } from '../trussScreening'
import type { MainSolidJob } from '../mainSolidProtocol'

export type MainSolidExpectation =
  | { kind: 'surfaceDeviation'; parts: number }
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
  | {
      kind: 'trimmedCurveOffset'
      createdId: string
      fillRule: 'nonzero' | 'evenodd'
      toleranceMm: number
      intersectionToleranceMm: number
    }
  | { kind: 'displayMesh'; triangles: number }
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
  | {
      kind: 'brepTool'
      id: string
      operation: import('../solidBrepTool').SolidBrepToolOptions['kind']
    }
  | { kind: 'meshContacts'; triangles: number; maxWork: number; maxContacts: number }
  | { kind: 'meshManifold'; objects: { id: string; vertices: number; triangles: number }[] }
  | { kind: 'meshRepair'; vertices: number; triangles: number }
  | { kind: 'meshTool'; tool: import('../meshToolOptions').MeshToolName }
  | { kind: 'sceneSection'; bodies: number }
  | {
      kind: 'meshBoolean'
      operation: ManifoldBooleanOp
      weldEpsilonMm: number
      relativeTolerance: number
      vertices: [number, number]
      triangles: [number, number]
      faceIds?: true
    }
  | { kind: 'meshImport'; repair: MeshImportRepairMode }
  | {
      kind: 'meshConvert'
      fileName: string
      byteLength: number
      target: import('../../exchange/meshFormats').MeshExportFormat
      repair: MeshImportRepairMode
    }
  | {
      kind: 'meshExport'
      target: import('../../exchange/meshFormats').MeshExportFormat
      vertices: number
      triangles: number
    }
  | { kind: 'truss'; nodes: number; members: number }
  | { kind: 'trussField'; members: number }
  | { kind: 'trussScreening'; members: number; responses: number }
  | { kind: 'printStrengthProfile'; profile: PrintStrengthProfile }
  | { kind: 'trussTopology'; nodes: number; members: number; cases: number }
  | { kind: 'solidLighten'; loads: number }
  | { kind: 'structuralSections'; axis: 'x' | 'y' | 'z'; stations: number[] }
  | { kind: 'bondedSolid'; nodes: number; tets: number; bonds: number }
  | {
      kind: Exclude<
        MainSolidJob['kind'],
        | 'offsetDeviation'
        | 'surfaceDeviation'
        | 'periodicBand'
        | 'periodicStockIntersection'
        | 'closedSsNetworkBoolean'
        | 'directHistory'
        | 'retainedFeature'
        | 'stepPmi'
        | 'surfaceBody'
        | 'surfaceAudit'
        | 'graphSnapshot'
        | 'fullRoundExchange'
        | 'stepExport'
        | 'frozenGraphBodyDisplay'
        | 'frozenGraphBodyRestore'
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
        | 'brepTool'
        | 'truss'
        | 'trussField'
        | 'trussScreening'
        | 'printStrengthProfile'
        | 'trussTopology'
        | 'solidLighten'
        | 'structuralSections'
        | 'bondedSolid'
        | 'meshContacts'
        | 'meshManifold'
        | 'meshRepair'
        | 'meshTool'
        | 'sceneSection'
        | 'meshBoolean'
        | 'meshImport'
        | 'meshConvert'
        | 'meshExport'
        | 'profilePrepare'
        | 'profileIntersections'
        | 'partialAnnularPreview'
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
  | { kind: 'directHistory'; request: import('../directEditPreview').DirectEditRequest }
  | {
      kind: 'retainedFeature'
      history: import('../../app/directFeatureHistory').DirectFeatureHistory
      targetId: string | null
    }
  | { kind: 'stepPmi'; request: import('../cadStepPmi').StepPmiRequest }
  | { kind: 'surfaceBody'; operation: GraphOperation | 1 | -1; tolerance: number }
  | { kind: 'surfaceAudit'; query: SurfaceInspection }
  | { kind: 'graphSnapshot'; operation: GraphOperation }
  | { kind: 'fullRoundExchange'; cursor: number }
  | { kind: 'stepExport'; scope: 'body' | 'assembly' | 'curves' | 'surfaces' }
  | { kind: 'frozenGraphBodyDisplay'; expected: FrozenGraphExpectation; segments: number }
  | { kind: 'frozenGraphBodyRestore'; expected: FrozenGraphExpectation }
  | { kind: 'sourceGraphG2Preview'; options: SourceGraphPreviewOptions & { maxWork: number } }
  | {
      kind: 'g2RunoutSurface'
      maxCells: number
      maxExactWork: number
      maxPatches: number
      tolerances: [number, number, number]
    }
  | { kind: 'surfaceBuild'; runoutId?: string; axialBodyId?: string }
