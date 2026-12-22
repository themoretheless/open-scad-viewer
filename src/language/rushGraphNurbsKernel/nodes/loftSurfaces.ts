import type { Value } from '../../rushGraphNurbsKernel'
import {
  boundaryFillNurbsSurfaces,
  clampedLoftNurbsCurves,
  closedLoftNurbsCurves,
  extrudeNurbsCurvePatches,
  gordonNurbsSurface,
  guidedLoftNurbsCurves,
  loftAlignedNurbsCurves,
  naturalLoftNurbsCurves,
  triangularNurbsPatch,
} from '../../../kernel/nurbsConstructors'
import {
  createCartesianGuidedLoft,
  createControlTangentCartesianGuidedLoft,
  createMappedNaturalLoft,
} from '../../../kernel/nurbsFoundation'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Guided and clamped lofts, boundary fills and curve networks. */
export function buildGuidedLoft(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'guided_loft_surface': {
      if (n.construction === 'cartesian') {
        const curves = n.inputs.map(needCurve),
          guides = n.guides.map(needCurve)
        const built =
          n.start_tangents && n.end_tangents
            ? createControlTangentCartesianGuidedLoft(
                curves,
                n.parameters,
                guides,
                n.guide_parameters,
                n.start_tangents,
                n.end_tangents,
                n.error_budget,
                n.max_cells,
                n.max_map_evaluations,
                n.section_mappings,
              )
            : createCartesianGuidedLoft(
                curves,
                n.parameters,
                guides,
                n.guide_parameters,
                n.error_budget,
                n.max_cells,
                n.max_map_evaluations,
                n.section_mappings,
              )
        constructionReports[key] = {
          ...built.certificate,
          sectionMappingCertificates: built.section_mapping_certificates,
          originalSectionCertificates: built.original_section_certificates,
        }
        result = { kind: 'surface', data: built.surface }
        break
      }
      result = {
        kind: 'surface',
        data: guidedLoftNurbsCurves(
          n.inputs.map(needCurve),
          n.parameters,
          n.guides.map(needCurve),
          n.guide_parameters,
          n.start_tangents,
          n.end_tangents,
        ),
      }
      break
    }
    case 'clamped_loft_surface':
      result = {
        kind: 'surface',
        data: clampedLoftNurbsCurves(n.inputs.map(needCurve), n.parameters, n.start_tangent, n.end_tangent),
      }
      break
    case 'surface_extrude_patches': {
      const patches = extrudeNurbsCurvePatches(needCurve(n.input), n.vector)
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'boundary_fill': {
      const patches = boundaryFillNurbsSurfaces(n.inputs.map(needCurve), n.center)
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'triangular_patch':
      result = {
        kind: 'surface',
        data: triangularNurbsPatch(needCurve(n.inputs[0]), needCurve(n.inputs[1]), needCurve(n.inputs[2])),
      }
      break
    case 'gordon_surface':
      result = {
        kind: 'surface',
        data: gordonNurbsSurface(n.u_curves.map(needCurve), n.v_curves.map(needCurve), n.parameters_u, n.parameters_v),
      }
      break
    case 'closed_loft_surface':
      result = { kind: 'surface', data: closedLoftNurbsCurves(n.inputs.map(needCurve), n.parameters) }
      break
    case 'natural_loft_surface': {
      if (n.section_mappings) {
        const built = createMappedNaturalLoft(n.inputs.map(needCurve), n.parameters, n.section_mappings)
        constructionReports[key] = {
          ...built.certificate,
          sectionMappingCertificates: built.section_mapping_certificates,
          originalSectionCertificates: built.original_section_certificates,
        }
        result = { kind: 'surface', data: built.surface }
      } else result = { kind: 'surface', data: naturalLoftNurbsCurves(n.inputs.map(needCurve), n.parameters) }
      break
    }
    case 'surface_loft':
      result = { kind: 'surface', data: loftAlignedNurbsCurves(n.inputs.map(needCurve)) }
      break
    default:
      return undefined
  }
  return result
}
