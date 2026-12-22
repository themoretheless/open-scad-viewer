import { PendingWheel, type WheelResolver } from './wheelBuild'
import { type ProgressiveBrepBody } from '../../kernel/geometry/brep'
import type { StationResolver } from '../rushGraphNurbsKernel'
import {
  PendingProgressiveStations,
  PendingProgressiveBody,
  PendingProgressiveMiter,
  PendingProgressiveSweep,
} from '../rushGraphNurbsKernel'
import type { BodyResolver, MiterResolver, OwnNurbsRequest, SweepResolver, Value } from '../rushGraphNurbsKernel'
import type { CertifiedMiterBoundaryOwner, NurbsBrep } from '../../kernel/geometry/brep'
import type { NurbsCurve } from '../../kernel/nurbsCurve'
import { evaluateSdf } from '../../kernel/geometry/sdf'
import type { SdfField } from '../../kernel/geometry/sdf'

import { buildNode } from './nodes'
import type { NativeNode, ResolverContext } from './resolverContext'
import { buildNativePrimitive } from './buildNativePrimitive'
import { createDirectEdits } from './directEdits'
export function createOwnNurbsResolver(
  nodes: Map<string, NativeNode>,
  request: OwnNurbsRequest,
  resolveSweep?: SweepResolver,
  resolveBody?: BodyResolver,
  resolveMiter?: MiterResolver,
  resolveStations?: StationResolver,
  resolveWheel?: WheelResolver,
) {
  const cache = new Map<string, Value>()
  const needCurve = (key: string) => {
    const result = get(key)
    if (result.kind !== 'curve') throw new Error(`Expected curve at ${key}.`)
    return result.data
  }
  const needSurface = (key: string) => {
    const result = get(key)
    if (result.kind !== 'surface') throw new Error(`Expected surface at ${key}.`)
    return result.data
  }
  const needMesh = (key: string) => {
    const result = get(key)
    if (result.kind !== 'mesh') throw new Error(`Expected tessellated mesh at ${key}.`)
    return result.data
  }
  const needBrep = (key: string): NurbsBrep => {
    const v = get(key)
    if (v.kind !== 'brep') throw new Error('Expected a B-rep body')
    return v.data
  }
  const needSdf = (key: string): SdfField => {
    const v = get(key)
    if (v.kind !== 'sdf') throw new Error('Expected SDF field')
    return v.data
  }
  const editDirect = createDirectEdits(needBrep, needSurface)
  const measuredGearSources = new Map<string, string>()
  const igesFiles = new Map<string, string>()
  const sharedStepFiles = new Map<string, string>()
  function requireStepFile(key: string): string {
    needBrep(key)
    const step = sharedStepFiles.get(key)
    if (!step) throw new Error('Expected a shared STEP assembly at ' + key)
    return step
  }
  const reconstructionReports: Record<string, unknown> = {}
  const progressiveBodySources = new Map<string, ProgressiveBrepBody>()
  const miterSources = new Map<string, CertifiedMiterBoundaryOwner>()
  const exactMiterPlacements = new Map<
    string,
    { body: CertifiedMiterBoundaryOwner; quantum: number; maxWork: number }
  >()
  const transferredTrimLoops = new Map<string, NurbsCurve[][]>()
  const constructionReports: Record<string, object> = {}
  const context: ResolverContext = {
    nodes,
    request,
    resolveSweep,
    resolveBody,
    resolveMiter,
    resolveStations,
    resolveWheel,
    get,
    needCurve,
    needSurface,
    needMesh,
    needBrep,
    needSdf,
    requireStepFile,
    editDirect,
    measuredGearSources,
    igesFiles,
    sharedStepFiles,
    reconstructionReports,
    progressiveBodySources,
    miterSources,
    exactMiterPlacements,
    transferredTrimLoops,
    constructionReports,
  }
  let meshTriangles = 0
  function get(key: string): Value {
    const cached = cache.get(key)
    if (cached) return cached
    const n = nodes.get(key)
    if (!n) throw new Error('Unknown node ' + key)
    let result: Value
    try {
      result = buildNativePrimitive(n) ?? buildNode(n, key, context)
    } catch (error) {
      if (
        error instanceof PendingWheel ||
        error instanceof PendingProgressiveStations ||
        error instanceof PendingProgressiveSweep ||
        error instanceof PendingProgressiveBody ||
        error instanceof PendingProgressiveMiter
      )
        throw error
      throw new Error(`Node ${key}: ${error instanceof Error ? error.message : 'NURBS operation failed.'}`, {
        cause: error,
      })
    }
    if (result.kind === 'sdf') evaluateSdf(result.data, [0, 0, 0])
    if (result.kind === 'mesh' && (meshTriangles += result.data.indices.length / 3) > 60000)
      throw new Error('NURBS graph mesh work exceeds 60000 triangles.')
    cache.set(key, result)
    return result
  }
  return {
    get,
    cache,
    directDocument: editDirect.document,
    constructionReports,
    reconstructionReports,
    exactMiterPlacements,
    transferredTrimLoops,
  }
}
