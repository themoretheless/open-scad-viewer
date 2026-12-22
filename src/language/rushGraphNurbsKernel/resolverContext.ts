import type { ProgressiveBrepBody } from '../../kernel/geometry/brep'
import type { CertifiedMiterBoundaryOwner, NurbsBrep } from '../../kernel/geometry/brep'
import type { NurbsCurve } from '../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../kernel/nurbsSurface'
import type { SdfField } from '../../kernel/geometry/sdf'
import type { compileRushGraphNurbs } from '../rushGraphNurbsCompiler'
import type {
  BodyResolver,
  MiterResolver,
  OwnNurbsRequest,
  StationResolver,
  SweepResolver,
  Value,
} from '../rushGraphNurbsKernel'
import type { createDirectEdits } from './directEdits'
import type { WheelResolver } from './wheelBuild'

export type NativeNode = ReturnType<typeof compileRushGraphNurbs>['resolved_document']['nodes'][number]

/** What one graph evaluation shares between its node builders: inputs by key, sources and reports. */
export interface ResolverContext {
  nodes: Map<string, NativeNode>
  request: OwnNurbsRequest
  resolveSweep: SweepResolver | undefined
  resolveBody: BodyResolver | undefined
  resolveMiter: MiterResolver | undefined
  resolveStations: StationResolver | undefined
  resolveWheel: WheelResolver | undefined
  get: (key: string) => Value
  needCurve: (key: string) => NurbsCurve
  needSurface: (key: string) => NurbsSurface
  needMesh: (key: string) => Extract<Value, { kind: 'mesh' }>['data']
  needBrep: (key: string) => NurbsBrep
  needSdf: (key: string) => SdfField
  requireStepFile: (key: string) => string
  editDirect: ReturnType<typeof createDirectEdits>
  measuredGearSources: Map<string, string>
  igesFiles: Map<string, string>
  sharedStepFiles: Map<string, string>
  reconstructionReports: Record<string, unknown>
  progressiveBodySources: Map<string, ProgressiveBrepBody>
  miterSources: Map<string, CertifiedMiterBoundaryOwner>
  exactMiterPlacements: Map<string, { body: CertifiedMiterBoundaryOwner; quantum: number; maxWork: number }>
  transferredTrimLoops: Map<string, NurbsCurve[][]>
  constructionReports: Record<string, object>
}
