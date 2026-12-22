import { buildProgressiveSweepNode } from '../buildProgressiveSweepNode'
import type { Value } from '../../rushGraphNurbsKernel'
import { transformCertifiedMiterBody, transformNurbsBrep } from '../../../kernel/geometry/brep'
import { transformNurbsCurve } from '../../../kernel/nurbsCurve'
import { transformNurbsSurface, transformNurbsSurfacePatches } from '../../../kernel/nurbsSurface'
import {
  approximateScrewNurbsSurfaces,
  autoGuidedLoftNurbsCurves,
  checkedPipeNurbsSurface,
  checkedProfileSweepNurbsSurface,
  checkedRibbonNurbsSurface,
  checkedVariablePipeNurbsSurface,
  controlTangentLoftNurbsCurves,
  coonsNurbsPatch,
  extrudeNurbsCurve,
  framedSweepNurbsCurve,
  loftNurbsCurves,
  matchNurbsLoftEnds,
  revolveNurbsCurve,
  scaledSweepNurbsCurve,
  sweepNurbsCurve,
  twistSweepNurbsCurve,
  twoGuideSweepNurbsCurve,
} from '../../../kernel/nurbsConstructors'
import {
  extrudePolygonProfile,
  loftPolygonSections,
  revolvePolygonProfile,
  sweepPolygonProfile,
} from '../../../kernel/geometry/polygon'
import {
  createAutoCartesianGuidedLoft,
  createAutoControlTangentCartesianGuidedLoft,
} from '../../../kernel/nurbsFoundation'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Extrusions, revolutions, simple sweeps and rigid placement. */
export function buildExtrusionOrSweep(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { get, needCurve, exactMiterPlacements, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'coons_patch':
      result = { kind: 'surface', data: coonsNurbsPatch(n.inputs.map(needCurve)) }
      break
    case 'ruled_surface':
      result = { kind: 'surface', data: loftNurbsCurves(n.inputs.map(needCurve)) }
      break
    case 'polygon_profile':
      result = { kind: 'profile', data: { outer: n.outer, holes: n.holes } }
      break
    case 'extrude': {
      const v = get(n.input)
      const vector = [0, 0, n.height]
      if (v.kind === 'curve') result = { kind: 'surface', data: extrudeNurbsCurve(v.data, vector) }
      else if (v.kind === 'profile') result = { kind: 'mesh', data: extrudePolygonProfile(v.data, vector) }
      else throw new Error('Extrude expects a NURBS curve or polygon profile')
      break
    }
    case 'revolve': {
      const v = get(n.input)
      if (v.kind === 'curve')
        result = { kind: 'surface', data: revolveNurbsCurve(v.data, [0, 0, 0], [0, 0, 1], n.angle) }
      else if (v.kind === 'profile') {
        if (v.data.holes?.length) throw new Error('Revolve with profile holes is not supported')
        result = { kind: 'mesh', data: revolvePolygonProfile(v.data.outer, n.angle, n.segments) }
      } else throw new Error('Revolve expects a NURBS curve or polygon profile')
      break
    }
    case 'polygon_extrude': {
      const v = get(n.input)
      if (v.kind !== 'profile') throw new Error('Expected polygon profile')
      result = { kind: 'mesh', data: extrudePolygonProfile(v.data, n.vector) }
      break
    }
    case 'polygon_sweep': {
      const v = get(n.input)
      if (v.kind !== 'profile') throw new Error('Expected polygon profile')
      if (v.data.holes?.length) throw new Error('Sweep with profile holes is not supported')
      result = { kind: 'mesh', data: sweepPolygonProfile(v.data.outer, n.path, n.up) }
      break
    }
    case 'polygon_loft':
      result = { kind: 'mesh', data: loftPolygonSections(n.sections) }
      break
    case 'surface_sweep':
      result = { kind: 'surface', data: sweepNurbsCurve(needCurve(n.inputs[0]), needCurve(n.inputs[1])) }
      break
    case 'twist_sweep':
      result = {
        kind: 'surface',
        data: twistSweepNurbsCurve(
          needCurve(n.inputs[0]),
          needCurve(n.inputs[1]),
          n.origin,
          n.axis,
          n.start_degrees,
          n.sweep_degrees,
        ),
      }
      break
    case 'two_guide_sweep':
      result = {
        kind: 'surface',
        data: twoGuideSweepNurbsCurve(
          needCurve(n.inputs[0]),
          needCurve(n.inputs[1]),
          needCurve(n.inputs[2]),
          n.width,
          n.axis_y,
          n.axis_z,
        ),
      }
      break
    case 'scaled_sweep':
      result = {
        kind: 'surface',
        data: scaledSweepNurbsCurve(needCurve(n.inputs[0]), needCurve(n.inputs[1]), n.scale, n.origin),
      }
      break
    case 'surface_extrude':
      result = { kind: 'surface', data: extrudeNurbsCurve(needCurve(n.input), n.vector) }
      break
    case 'surface_revolve':
      result = { kind: 'surface', data: revolveNurbsCurve(needCurve(n.input), n.origin, n.axis, n.angle) }
      break
    case 'transform': {
      const m = n.matrix
      const v = get(n.input)
      if (v.kind === 'curve') result = { kind: 'curve', data: transformNurbsCurve(v.data, m) }
      else if (v.kind === 'surface') result = { kind: 'surface', data: transformNurbsSurface(v.data, m) }
      else if (v.kind === 'patches')
        result = {
          kind: 'patches',
          data: { patches: transformNurbsSurfacePatches(v.data.patches, m), faceIds: [...v.data.faceIds] },
        }
      else if (v.kind === 'brep') {
        const source = exactMiterPlacements.get(n.input)
        if (source) {
          const placed = transformCertifiedMiterBody(source.body, m, {
            quantum: source.quantum,
            maxWork: source.maxWork,
            maxDeviation: source.body.boundaryCertificate.budget,
          })
          constructionReports[key] = placed
          exactMiterPlacements.set(key, { ...source, body: placed })
          result = { kind: 'brep', data: placed.model }
        } else result = { kind: 'brep', data: transformNurbsBrep(v.data, m) }
      } else throw new Error('Transform spline control data before tessellation.')
      break
    }
    default:
      return undefined
  }
  return result
}

/** Progressive, framed, ribbon, pipe and screw surfaces. */
export function buildSweptSurface(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { resolveSweep, needCurve, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'progressive_sweep': {
      const builtSweep = buildProgressiveSweepNode(n, needCurve, resolveSweep)
      constructionReports[key] = {
        ...builtSweep.report,
        levels: builtSweep.levels,
        profilePatchRanges: builtSweep.profilePatchRanges,
      }
      result = {
        kind: 'patches',
        data: { patches: builtSweep.patches!, faceIds: builtSweep.patches!.map((_, i) => i) },
      }
      break
    }
    case 'profile_sweep': {
      const sweep = checkedProfileSweepNurbsSurface(
        needCurve(n.inputs[0]),
        needCurve(n.inputs[1]),
        n.scale,
        n.normal,
        n.sections,
        n.max_deviation,
      )
      if (!sweep.report.accepted || !sweep.surface)
        throw new Error(
          `Profile sweep continuous deviation is unproved within ${sweep.report.budget}mm (${sweep.report.continuousCertificate?.reason ?? 'unresolved'}); refine sections or split the path`,
        )
      constructionReports[key] = sweep.report
      result = { kind: 'surface', data: sweep.surface }
      break
    }
    case 'framed_sweep': {
      const sweep = framedSweepNurbsCurve(
        needCurve(n.inputs[0]),
        needCurve(n.inputs[1]),
        n.normal,
        n.sections,
        n.max_deviation,
      )
      if (!sweep.report.accepted || !sweep.surface)
        throw new Error(
          `Framed sweep sampled refinement ${sweep.report.sampledControlDeviation}mm exceeds ${sweep.report.budget}mm; refine sections or split the path`,
        )
      constructionReports[key] = sweep.report
      result = { kind: 'surface', data: sweep.surface }
      break
    }
    case 'ribbon_surface': {
      const pipe = checkedRibbonNurbsSurface(
        needCurve(n.input),
        needCurve(n.width_law),
        n.normal,
        n.sections,
        n.max_deviation,
      )
      if (!pipe.report.accepted || !pipe.surface)
        throw new Error(
          `Ribbon sampled refinement ${pipe.report.sampledControlDeviation}mm exceeds ${pipe.report.budget}mm; refine sections or split the path`,
        )
      constructionReports[key] = pipe.report
      result = { kind: 'surface', data: pipe.surface }
      break
    }
    case 'variable_pipe_surface': {
      const pipe = checkedVariablePipeNurbsSurface(
        needCurve(n.input),
        needCurve(n.radius_law),
        n.normal,
        n.sections,
        n.max_deviation,
      )
      if (!pipe.report.accepted || !pipe.surface)
        throw new Error(
          `Variable pipe sampled refinement ${pipe.report.sampledControlDeviation}mm exceeds ${pipe.report.budget}mm; refine sections or split the path`,
        )
      constructionReports[key] = pipe.report
      result = { kind: 'surface', data: pipe.surface }
      break
    }
    case 'pipe_surface': {
      const pipe = checkedPipeNurbsSurface(needCurve(n.input), n.radius, n.normal, n.sections, n.max_deviation)
      if (!pipe.report.accepted || !pipe.surface)
        throw new Error(
          `Pipe sampled refinement ${pipe.report.sampledControlDeviation}mm exceeds ${pipe.report.budget}mm; refine sections or split the path`,
        )
      constructionReports[key] = pipe.report
      result = { kind: 'surface', data: pipe.surface }
      break
    }
    case 'screw_surface': {
      const approximation = approximateScrewNurbsSurfaces(
        needCurve(n.input),
        n.origin,
        n.axis,
        n.height,
        n.turns,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = {
        kind: 'patches',
        data: { patches: approximation.patches, faceIds: approximation.patches.map((_, i) => i) },
      }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Lofts with tangent control and automatic guides. */
export function buildLoftSurface(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'control_tangent_loft_surface':
      result = {
        kind: 'surface',
        data: controlTangentLoftNurbsCurves(n.inputs.map(needCurve), n.parameters, n.start_tangents, n.end_tangents),
      }
      break
    case 'auto_guided_loft_surface': {
      if (n.construction === 'cartesian') {
        const curves = n.inputs.map(needCurve),
          guides = n.guides.map(needCurve)
        const built =
          n.start_tangents && n.end_tangents
            ? createAutoControlTangentCartesianGuidedLoft(
                curves,
                n.parameters,
                guides,
                n.start_tangents,
                n.end_tangents,
                n.budget,
                n.parameter_tolerance,
                n.max_cells,
                n.max_map_evaluations,
                n.section_mappings,
              )
            : createAutoCartesianGuidedLoft(
                curves,
                n.parameters,
                guides,
                n.budget,
                n.parameter_tolerance,
                n.max_cells,
                n.max_map_evaluations,
                n.section_mappings,
              )
        constructionReports[key] = {
          ...built.certificate,
          guideParameters: built.guide_parameters,
          guideOrder: built.guide_order,
          reversed: built.reversed,
          sectionErrorUpper: built.section_error_upper,
          guideErrorUpper: built.guide_error_upper,
          sectionMappingCertificates: built.section_mapping_certificates,
          originalSectionCertificates: built.original_section_certificates,
        }
        result = { kind: 'surface', data: built.surface }
        break
      }
      const built = autoGuidedLoftNurbsCurves(
        n.inputs.map(needCurve),
        n.parameters,
        n.guides.map(needCurve),
        n.budget,
        n.parameter_tolerance,
        n.section_mappings,
      )
      constructionReports[key] = {
        method: 'automatic-loft-alignment',
        guideParameters: built.guide_parameters,
        guideOrder: built.guide_order,
        reversed: built.reversed,
        sectionErrorUpper: built.section_error_upper,
        guideErrorUpper: built.guide_error_upper,
        sectionMappingCertificates: built.section_mapping_certificates,
        originalSectionCertificates: built.original_section_certificates,
      }
      result = { kind: 'surface', data: built.surface }
      break
    }
    case 'loft_match_surface': {
      const start = n.start_reference
        ? {
            reference: needSurface(n.start_reference),
            boundary: n.start_boundary,
            order: n.order as 1 | 2,
            scale: n.start_scale,
            reverse: n.start_reverse,
          }
        : undefined
      const end = n.end_reference
        ? {
            reference: needSurface(n.end_reference),
            boundary: n.end_boundary,
            order: n.order as 1 | 2,
            scale: n.end_scale,
            reverse: n.end_reverse,
          }
        : undefined
      const built = matchNurbsLoftEnds(
        needSurface(n.input),
        n.sections.map(needCurve),
        n.parameters,
        n.budget,
        start,
        end,
        n.guides.map(needCurve),
        n.guide_parameters,
      )
      constructionReports[key] = {
        method: 'loft-end-jets',
        seams: built.seams,
        sectionErrorUpper: built.section_error_upper,
        guideErrorUpper: built.guide_error_upper,
      }
      result = { kind: 'surface', data: built.surface }
      break
    }
    default:
      return undefined
  }
  return result
}
