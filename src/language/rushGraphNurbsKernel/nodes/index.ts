import { buildFreeformEdit, buildExactEdit, buildExactJoin } from './curveSurfaceEdits'
import {
  buildDistanceAndTravelQuery,
  buildPeriodicTrimQuery,
  buildFieldAnalysis,
  buildGeometryQuery,
} from './measurementNodes'
import { buildSurfaceGapQuery, buildMotionClearance } from './clearanceNodes'
import { buildProfileAndCloudFit, buildApproximation, buildBlendSurface } from './fittingNodes'
import { buildPlaneSection, buildPlanarToolpath, buildSectionSolid, buildSectionMeasure } from './sectionNodes'
import { buildTrimInput, buildTrimMeasure, buildUvChart } from './trimNodes'
import { buildAnalyticCurve, buildHelixCurve, buildShapedSurface } from './curveShapes'
import { buildExtrusionOrSweep, buildSweptSurface, buildLoftSurface } from './sweepSurfaces'
import { buildGuidedLoft } from './loftSurfaces'
import { buildMiterSweep, buildSectionLoftBody, buildProgressiveSweepBody } from './sweepBodies'
import { buildMeshOrField, buildDisplayMesh } from './meshNodes'
import { buildBrepPrimitive, buildMachineElement, buildProfileChain } from './mechanicalNodes'
import { buildStepQuery, buildStepAssembly, buildExchangeFile } from './exchangeNodes'
import { buildPatchShell, buildBrepEdit } from './bodyEdits'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NativeNode, ResolverContext } from '../resolverContext'

type NodeBuilder = (n: NativeNode, key: string, ctx: ResolverContext) => Value | undefined

/** Every operation belongs to exactly one builder, so their order does not matter. */
const BUILDERS: readonly NodeBuilder[] = [
  buildFreeformEdit,
  buildExactEdit,
  buildExactJoin,
  buildDistanceAndTravelQuery,
  buildPeriodicTrimQuery,
  buildFieldAnalysis,
  buildGeometryQuery,
  buildSurfaceGapQuery,
  buildMotionClearance,
  buildProfileAndCloudFit,
  buildApproximation,
  buildBlendSurface,
  buildPlaneSection,
  buildPlanarToolpath,
  buildSectionSolid,
  buildSectionMeasure,
  buildTrimInput,
  buildTrimMeasure,
  buildUvChart,
  buildAnalyticCurve,
  buildHelixCurve,
  buildShapedSurface,
  buildExtrusionOrSweep,
  buildSweptSurface,
  buildLoftSurface,
  buildGuidedLoft,
  buildMiterSweep,
  buildSectionLoftBody,
  buildProgressiveSweepBody,
  buildMeshOrField,
  buildDisplayMesh,
  buildBrepPrimitive,
  buildMachineElement,
  buildProfileChain,
  buildStepQuery,
  buildStepAssembly,
  buildExchangeFile,
  buildPatchShell,
  buildBrepEdit,
]

export function buildNode(n: NativeNode, key: string, ctx: ResolverContext): Value {
  for (const build of BUILDERS) {
    const value = build(n, key, ctx)
    if (value) return value
  }
  throw new Error(`Unsupported native geometry operation ${n.op}`)
}
