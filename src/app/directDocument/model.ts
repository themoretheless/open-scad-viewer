import type { SolidTexture } from '../../kernel/solidTexture'
import type { SourceBodyRecord } from '../../kernel/sourceBodyArchive'
import type { BezierPathJson } from '../../kernel/geometry/path2d'
import type { BrepProfile } from '../../kernel/geometry/brepProfile'
import type { NurbsBrep } from '../../kernel/geometry/brep'
import type { PolygonMesh } from '../../kernel/geometry/polygon'
import type { SolidInstanceLink } from '../../kernel/solidInstances'
import type { SolidNurbsCurve, SolidNurbsSurface } from '../../kernel/solidNurbs'
import type { DirectStepDisplay, DirectStepSceneProduct, DirectStepSceneTree } from '../../kernel/cadNurbsStep'
import type { DirectFeatureHistory } from '../directFeatureHistory'
import type { SketchDimension } from '../directDimensions'
import type { DirectCPlane, DirectPivot } from '../directPivots'
import type { AnalyticCurve, SketchPlane } from '../directSketchGeometry'
import type { DocumentLengthUnit } from '../documentUnits'
import type { PinnedMeasurement } from '../pinnedMeasurements'
import type { SketchConstraint } from '../sketchConstraints'
import type { SketchCurveConstraint } from '../sketchCurveConstraints'
import type { SlotDefinition } from '../sketchPrimitives'

export type Point2 = [number, number]
export interface DirectSketch {
  group?: string
  id: string
  name: string
  points: Point2[]
  closed: boolean
  editablePath?: BezierPathJson
  retainedProfile?: BrepProfile
  analytic?: AnalyticCurve
  plane?: SketchPlane
  supportBodyId?: string
  dimensions?: SketchDimension[]
  constraints?: SketchConstraint[]
  curveConstraints?: SketchCurveConstraint[]
  /** Centre-line definition of an exact slot (retained profile), so its length and width stay editable. */
  slot?: SlotDefinition
}
/** `group` names a flat, optional grouping shown in the scene list. Bodies built from
 * source share one, so a rebuild can be recognised, replaced or deleted as a unit. */
export interface DirectMaterial {
  name: string
  color: string
  metallic?: number
  roughness?: number
  opacity?: number
  texture?: SolidTexture
}
export interface DirectBody {
  id: string
  name: string
  mesh: PolygonMesh
  brep?: NurbsBrep
  group?: string
  material?: DirectMaterial
  instance?: SolidInstanceLink
  livePattern?: import('../liveBodyPattern').LiveBodyPattern
  /** Native Full Round history; `mesh` is its display cache and `brep` is absent. */
  exactFullRound?: import('../directExactFullRound').DirectExactFullRound
  featureHistory?: DirectFeatureHistory
  gearRecipe?: Extract<import('../../kernel/geometry/brep/directEdit').DirectStock, { kind: 'gear' }>
  directJournal?: import('../../kernel/geometry/brep/directEdit').DirectDocument
  /** Threads that the imported STEP file names on faces of this body. */
  importedThreads?: import('../importedThreads').ImportedThread[]
}
/** A group owns the source its bodies were built from, so it stays editable and rebuildable. */
export interface DirectGroup {
  name: string
  source: string
  parent?: string
  /** Row-major affine placement relative to the parent group. */
  matrix?: number[][]
}
export interface DirectInterchangeMetadata {
  step?: {
    route: string
    retained: boolean
    refusalBoundary: string[]
    identityLoss: string[]
    metadataLoss: string[]
    definitionIdentities: string[]
    occurrenceIdentities: string[]
    productHierarchy: string[]
    externalReferences: string[]
    sceneTree?: DirectStepSceneTree
    display?: DirectStepDisplay
    xde?: DirectStepSceneProduct[]
    lod0CacheKey?: string
    lod0ShellCacheKeys?: string[]
  }
}
export interface DirectDocument {
  sourceBodies?: SourceBodyRecord[]
  version: 1
  blenderProjectId?: string
  units?: DocumentLengthUnit
  /** Picture that lights the Solid scene; absent for the plain light. */
  environment?: string
  pivots?: DirectPivot[]
  cplane?: DirectCPlane
  sketches: DirectSketch[]
  bodies: DirectBody[]
  curves?: SolidNurbsCurve[]
  surfaces?: SolidNurbsSurface[]
  groups?: DirectGroup[]
  interchange?: DirectInterchangeMetadata
  pinnedMeasurements?: PinnedMeasurement[]
}

export const emptyDirectDocument = (): DirectDocument => ({
  version: 1,
  sketches: [],
  bodies: [],
  curves: [],
  surfaces: [],
})
