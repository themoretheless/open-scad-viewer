import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Queries, part names and mass properties of STEP assemblies. */
export function buildStepQuery(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { get, needBrep, requireStepFile, sharedStepFiles, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'step_ray_crossings':
    case 'step_first_ray_crossing':
    case 'step_group_clearances':
    case 'step_group_minimum_gap':
    case 'step_ray_candidates':
    case 'step_ray_intervals':
    case 'step_ray_length':
    case 'qualify_step_instance':
    case 'step_ray_coverage':
    case 'step_ray_multiplicity':
    case 'step_pair_clearance':
    case 'step_clearance_checks':
    case 'step_minimum_clearance':
    case 'step_polyhedral_sections': {
      const { id: _id, input, op, ...parameters } = n
      const step = requireStepFile(input)
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep }>(op, { ...parameters, step })
      sharedStepFiles.set(key, step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'step_cut_stock':
    case 'step_fuse_instances':
    case 'step_revision_delta':
    case 'step_split_instance':
    case 'step_stock_delta':
    case 'step_slice_layers':
    case 'step_clip_material':
    case 'step_free_space':
    case 'step_interference_regions':
    case 'step_interference_material':
    case 'step_interference_groups':
    case 'step_group_interferences': {
      const { id: _id, input, op, ...parameters } = n
      const step = requireStepFile(input)
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep }>(op, { ...parameters, step })
      if (op === 'step_interference_groups') sharedStepFiles.set(key, step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'name_step_parts':
    case 'read_step_names':
    case 'step_parts_list':
    case 'compress_step_definition':
    case 'bake_step_scales':
    case 'select_step_parts':
    case 'name_step_variant':
    case 'append_named_parts':
    case 'consolidate_named_parts':
    case 'compare_parts_lists': {
      const { id: _id, input, op, ...args } = n
      const target = 'target_geometry' in args ? args.target_geometry : undefined
      const extra = target
        ? op === 'name_step_variant'
          ? { model: needBrep(target) }
          : { otherStep: requireStepFile(target) }
        : {}
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep; step: string }>(op, {
        ...args,
        step: requireStepFile(input),
        ...extra,
      })
      sharedStepFiles.set(key, report.step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'measure_bearing_inertia':
    case 'balance_two_planes':
    case 'balance_fixed_sites':
    case 'combine_assembly_mass':
    case 'place_assembly_mass':
    case 'affine_assembly_mass':
    case 'subtract_assembly_mass':
    case 'add_assembly_point_mass': {
      const { id: _id, input, op, ...args } = n
      const model = needBrep(input)
      const massProperties = (node: string) => {
        get(node)
        const upstream = constructionReports[node]
        if (!upstream || !('measurement' in upstream)) throw new Error('Select a STEP branch mass measurement')
        return (upstream.measurement as { report: object }).report
      }
      const other = 'target_geometry' in args ? { component: massProperties(args.target_geometry) } : {}
      const report = callGeometryRust<object>(op, { ...args, ...other, properties: massProperties(input) })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    default:
      return undefined
  }
  return result
}

/** STEP assemblies, placements and groups. */
export function buildStepAssembly(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needBrep, requireStepFile, sharedStepFiles, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'make_step_assembly':
    case 'step_part_tolerances':
    case 'set_scaled_step_placement':
    case 'step_occurrence_bounds':
    case 'step_proximity_pairs':
    case 'step_common_material':
    case 'step_interferences':
    case 'step_material_volume':
    case 'step_material_centroid':
    case 'step_material_inertia':
    case 'step_material_area':
    case 'step_principal_inertia':
    case 'step_mass_properties': {
      const { id: _id, input, op, ...parameters } = n
      const source =
        'inputs' in parameters
          ? { models: [input, ...parameters.inputs].map(id => needBrep(id)) }
          : { step: requireStepFile(input) }
      const { model, step, ...report } = callGeometryRust<{
        model: NurbsBrep
        step: string | null
        definitionCount: number
        occurrenceCount: number
      }>(op, { ...parameters, ...source })
      if (step) sharedStepFiles.set(key, step)
      constructionReports[key] = { measurement: { operation: op, report: { ...report, ...(step && { step }) } } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'move_step_group':
    case 'copy_step_group':
    case 'replace_step_variant':
    case 'open_step_file':
    case 'read_shared_step':
    case 'replace_step_part':
    case 'replace_step_instance':
    case 'place_step_instance':
    case 'remove_step_instance':
    case 'add_step_instance':
    case 'insert_step_solid':
    case 'append_step_assembly':
    case 'deduplicate_step_parts':
    case 'extract_step_instances': {
      const { id: _id, op, ...parameters } = n
      const step = 'step_text' in parameters ? parameters.step_text : requireStepFile(parameters.input)
      const target = 'target_geometry' in parameters ? parameters.target_geometry : undefined
      const additional = target
        ? op === 'append_step_assembly'
          ? { otherStep: requireStepFile(target) }
          : { model: needBrep(target) }
        : {}
      const {
        model,
        step: output,
        ...report
      } = callGeometryRust<{ model: NurbsBrep; step: string; definitionCount: number; occurrenceCount: number }>(
        op === 'open_step_file' ? 'read_shared_step' : op,
        {
          ...Object.fromEntries(Object.entries(parameters).filter(([k]) => k !== 'step_text')),
          ...additional,
          step,
        },
      )
      const attachment = op === 'open_step_file' ? step : output
      sharedStepFiles.set(key, attachment)
      constructionReports[key] = { measurement: { operation: op, report: { ...report, step: attachment } } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'planet_gear_occurrences':
    case 'planet_occurrences_step':
    case 'planetary_gear_set_step': {
      const { id: _id, op, pressure_angle, helix_angle, ...spec } = n
      const { model, ...report } = callGeometryRust<{
        model: NurbsBrep
        step: string | null
        placements: number[][][]
      }>(op, {
        ...spec,
        pressureAngle: pressure_angle,
        helixAngle: helix_angle,
      })
      if (report.step) sharedStepFiles.set(key, report.step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'verified_bevel_gear': {
      const { id: _id, op, ...spec } = n
      const { model, ...report } = callGeometryRust<{
        model: NurbsBrep
        worldErrorUpperMm: number
        solidGeometryCertified: boolean
      }>(op, spec)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'group_step_parts':
    case 'style_step_occurrences':
    case 'read_occurrence_styles':
    case 'export_step_branch':
    case 'replace_step_branch_leaf':
    case 'move_step_branch':
    case 'step_branch_parts':
    case 'step_branch_bounds':
    case 'step_branch_mass': {
      const { id: _id, input, op, ...args } = n
      const target = 'target_geometry' in args ? { model: needBrep(args.target_geometry) } : {}
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep; step: string }>(op, {
        ...args,
        ...target,
        step: requireStepFile(input),
      })
      sharedStepFiles.set(key, report.step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    default:
      return undefined
  }
  return result
}

/** IGES files and compact STEP bodies. */
export function buildExchangeFile(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { get, needBrep, igesFiles, sharedStepFiles, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'export_iges_body': {
      const model = needBrep(n.input)
      const { text, ...report } = callGeometryRust<{ text: string }>('brep_nurbs_export_iges_v2', { model })
      igesFiles.set(key, text)
      constructionReports[key] = { measurement: { operation: n.op, report: { ...report, iges: text } } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'open_iges_curve': {
      const curve = callGeometryRust<NurbsCurve>('import_iges_curve', {
        text: n.iges_text,
        directory_entry: n.directory_entry,
      })
      constructionReports[key] = {
        measurement: {
          operation: n.op,
          report: {
            domain: [curve.knots[curve.degree], curve.knots[curve.controlPoints.length]],
            periodic: curve.periodic ?? false,
            weights: curve.weights,
          },
        },
      }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'open_iges_surface': {
      const surface = callGeometryRust<NurbsSurface>('import_iges_surface', {
        text: n.iges_text,
        directory_entry: n.directory_entry,
      })
      constructionReports[key] = {
        measurement: {
          operation: n.op,
          report: {
            domainU: [surface.knotsU[surface.degreeU], surface.knotsU[surface.controlPoints.length]],
            domainV: [surface.knotsV[surface.degreeV], surface.knotsV[surface.controlPoints[0]!.length]],
            periodicU: surface.periodicU ?? false,
            periodicV: surface.periodicV ?? false,
            weights: surface.weights,
          },
        },
      }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'open_iges_file':
    case 'reopen_iges_body': {
      if (n.op === 'reopen_iges_body') get(n.input)
      const text = n.op === 'open_iges_file' ? n.iges_text : igesFiles.get(n.input)
      if (text === undefined) throw new Error('Select an exported IGES body')
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep }>('brep_nurbs_import_iges_v2', { text })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'compact_body_step':
    case 'compact_product_step': {
      const { id: _id, input, op, ...settings } = n
      const model = needBrep(input)
      const report = callGeometryRust<{ step: string }>(op, { model, ...settings })
      sharedStepFiles.set(key, report.step)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model, stepText: report.step }
      break
    }
    default:
      return undefined
  }
  return result
}
