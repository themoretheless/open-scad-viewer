import type { DirectBody } from '../app/directModeling'
import {
  constantFilletFamily,
  exactConvexChamfer,
  exactAnnularFillet,
  exactLayeredPrismFillet,
  exactSimplePrismFillet,
  exactVariableRadiusFillet,
  exactValence3CornerBlend,
  generalEdgeFinish,
  openRimG2Body,
  smoothEdgeFinish,
  taperedEdgeRound,
  tessellateNurbsBrep,
  type AuditedBrepFeature,
  type NurbsBrep,
} from './geometry/brep'
import { assertBrepCapabilityAllowsTopology } from './geometry/brepCapability'
import { rethrowUnlessRefusal } from './geometry/kernelRefusal'
import { expectIndependentGeometry } from '../app/directHistoryGuards'
import { selectedBrepStraightEdge, solidTopology } from '../app/directSolidTools'

type FilletOptions = { mode: 'constant' | 'variable' | 'corner'; endRadius: number }

function audited(result: AuditedBrepFeature, capability: AuditedBrepFeature['certificate']['capability']) {
  if (
    result.certificate.capability !== capability ||
    !result.certificate.complete ||
    !result.audit.ok ||
    !result.namingComplete
  )
    throw Error('The exact edge feature did not pass its geometry and identity audit.')
  return result
}

function constantFillet(model: NurbsBrep, edges: number[], size: number) {
  switch (constantFilletFamily(model, edges)) {
    case 'annular':
      return audited(exactAnnularFillet(model, edges, size), 'exact-annular-circular-edge-fillet/1')
    case 'layered':
      return audited(exactLayeredPrismFillet(model, edges, size), 'exact-layered-prism-edge-fillet/1')
    default:
      return audited(exactSimplePrismFillet(model, edges, size), 'exact-simple-prism-convex-edge-fillet/1')
  }
}

/** The constructors of single families come first: saved histories repeat their results bit by bit. */
function authorEdgeFeature(
  model: NurbsBrep,
  edges: number[],
  size: number,
  kind: 'fillet' | 'chamfer',
  fillet: FilletOptions,
): AuditedBrepFeature {
  if (kind === 'fillet' && fillet.mode === 'variable') {
    assertBrepCapabilityAllowsTopology('exact-variable-radius-fillet/1')
    const radii: [number, number][] = [[size, fillet.endRadius]]
    try {
      return audited(exactVariableRadiusFillet(model, edges, radii), 'exact-variable-radius-fillet/1')
    } catch (error) {
      rethrowUnlessRefusal(error)
      // One radius stays with the constant rounds, and other bodies take one edge at a time.
      if (edges.length !== 1 || size === fillet.endRadius) throw error
      assertBrepCapabilityAllowsTopology('general-edge-finish/1')
      return audited(taperedEdgeRound(model, edges[0]!, radii[0]!), 'general-edge-finish/1')
    }
  }
  if (kind === 'fillet' && fillet.mode === 'corner') {
    assertBrepCapabilityAllowsTopology('exact-valence3-corner-blend/1')
    return audited(exactValence3CornerBlend(model, edges, size), 'exact-valence3-corner-blend/1')
  }
  try {
    const result =
      kind === 'chamfer'
        ? audited(exactConvexChamfer(model, edges, size), 'exact-convex-straight-edge-chamfer/1')
        : constantFillet(model, edges, size)
    assertBrepCapabilityAllowsTopology(result.certificate.capability)
    return result
  } catch (error) {
    rethrowUnlessRefusal(error)
    // Its refusal is about any body and names the edge that does not fit.
    assertBrepCapabilityAllowsTopology('general-edge-finish/1')
    return audited(generalEdgeFinish(model, edges, size, kind), 'general-edge-finish/1')
  }
}

/** Replaces edges by faces with the curvature of both neighbours. The transition of a single open edge comes first. */
export function smoothEdgeBody(model: NurbsBrep, edges: number[], setbacks: [number, number]): NurbsBrep {
  if (edges.length === 1) {
    try {
      return openRimG2Body(model, edges[0]!, setbacks)
    } catch (error) {
      rethrowUnlessRefusal(error)
    }
  }
  assertBrepCapabilityAllowsTopology('general-edge-finish/1')
  return audited(smoothEdgeFinish(model, edges, setbacks), 'general-edge-finish/1').model
}

/** Display edge indices are resolved uniquely to authored edges by the native kernel. */
export function solidExactEdgeFeature(
  body: DirectBody,
  displayEdges: number[],
  size: number,
  kind: 'fillet' | 'chamfer',
  source: 'display' | 'brep' = 'display',
  fillet: FilletOptions = { mode: 'constant', endRadius: size },
) {
  if (!body.brep) throw Error('Select a B-rep body for an exact edge feature.')
  expectIndependentGeometry(body)
  const topology = source === 'display' ? solidTopology(body.mesh) : null
  const edges = displayEdges.map(index => {
    if (source === 'brep') {
      if (!Number.isInteger(index) || !body.brep!.edges[index]) throw Error('Select an existing B-rep edge.')
      return index
    }
    const edge = topology!.edges[index]
    if (!edge) throw Error('Select an existing straight edge before applying the feature.')
    return selectedBrepStraightEdge(body, [edge.a, edge.b])
  })
  const result = authorEdgeFeature(body.brep, edges, size, kind, fillet)
  return { body: { ...body, brep: result.model, mesh: tessellateNurbsBrep(result.model, 12) }, evidence: result }
}
