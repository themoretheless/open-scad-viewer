import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import {
  createBrepBox,
  createBrepCylinder,
  createBrepFrustum,
  createBrepGear,
  createBrepSphere,
  createBrepTorus,
  createBrepTube,
  extrudeBrepCurves,
  extrudeBrepPolygon,
  revolveBrepProfile,
} from '../../../kernel/geometry/brep'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import { extrudeNurbsCurve } from '../../../kernel/nurbsConstructors'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** B-rep primitives, gears, revolutions and extrusions. */
export function buildBrepPrimitive(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { get, needCurve, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_box':
      result = { kind: 'brep', data: createBrepBox(n.min, n.max) }
      break
    case 'brep_sphere':
      result = { kind: 'brep', data: createBrepSphere(n.radius) }
      break
    case 'brep_gear': {
      const spec = {
        module: n.module,
        teeth: n.teeth,
        height: n.height,
        pressureAngle: n.pressure_angle,
        helixAngle: n.helix_angle,
        herringbone: n.herringbone,
        bore: n.bore,
        internal: n.internal,
        rimWidth: n.rim_width,
        clearance: n.clearance,
        backlash: n.backlash,
      }
      const inspect = n.inspect_spans || n.span_count !== undefined || n.measured_span_mm !== undefined
      const span = inspect
        ? callGeometryRust<{
            counts: number[]
            nominalWidthMm: [number, number] | null
            inferredThinningMm: [number, number] | null
          }>('brep_nurbs_gear_span', {
            ...spec,
            ...(n.span_count !== undefined && { spanCount: n.span_count }),
            ...(n.measured_span_mm && { measuredSpanMm: n.measured_span_mm }),
          })
        : undefined
      if (n.verified_profile) {
        const { model, ...report } = callGeometryRust<{
          model: NurbsBrep
          profileErrorUpperMm: number
          idealWallErrorUpperMm: number
          profileWinding: number[]
          solidGeometryCertified: boolean
        }>('brep_nurbs_verified_gear', spec)
        result = { kind: 'brep', data: model }
        constructionReports[key] = {
          measurement: { operation: 'brep_nurbs_verified_gear', report: { ...report, ...span } },
        }
      } else {
        result = { kind: 'brep', data: createBrepGear(spec) }
        if (span) constructionReports[key] = { measurement: { operation: 'brep_nurbs_gear_span', report: span } }
      }
      break
    }
    case 'brep_torus':
      result = { kind: 'brep', data: createBrepTorus(n.major_radius, n.minor_radius) }
      break
    case 'brep_cylinder':
      result = { kind: 'brep', data: createBrepCylinder(n.radius, n.height) }
      break
    case 'brep_frustum':
      result = { kind: 'brep', data: createBrepFrustum(n.bottom_radius, n.top_radius, n.height) }
      break
    case 'brep_tube':
      result = { kind: 'brep', data: createBrepTube(n.outer_radius, n.inner_radius, n.height) }
      break
    case 'brep_revolve': {
      const profile = get(n.input)
      if (profile.kind !== 'profile' || profile.data.holes?.length)
        throw new Error('Exact revolve requires one polygon profile without holes')
      result = { kind: 'brep', data: revolveBrepProfile(profile.data.outer as [number, number][], n.angle) }
      break
    }
    case 'brep_extrude': {
      const profile = get(n.input)
      if (profile.kind !== 'profile') throw new Error('Expected a polygon profile')
      result = {
        kind: 'brep',
        data: extrudeBrepPolygon(
          profile.data.outer as [number, number][],
          Math.min(0, n.height),
          Math.max(0, n.height),
          profile.data.holes as [number, number][][],
        ),
      }
      break
    }
    case 'brep_extrude_curves':
      result = {
        kind: 'brep',
        data: extrudeBrepCurves(
          n.loops.map(wire => wire.map(needCurve)),
          n.z_min,
          n.z_max,
        ),
      }
      break
    default:
      return undefined
  }
  return result
}

/** Cams, racks, worms, threads and gear pairs. */
export function buildMachineElement(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { nodes, resolveWheel, needBrep, measuredGearSources, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'radial_cam_profile':
    case 'radial_cam_walls': {
      const { id: _id, op, ...args } = n
      const { curves, ...report } = callGeometryRust<{
        curves: NurbsCurve[]
        spans: number
        stop: string
        maxSampledErrorMm: number
        maxSampledPressureAngleRadians: number
        sampledUndercut: boolean
      }>('radial_cam_profile', args)
      constructionReports[key] = { measurement: { operation: op, report: { ...report, pieces: curves.length } } }
      if (n.op === 'radial_cam_profile') {
        const curve = curves[n.piece]
        if (!curve) throw new Error('Cam profile piece outside the generated range')
        result = { kind: 'curve', data: curve }
      } else {
        const patches = curves.map(curve => extrudeNurbsCurve(curve, n.vector))
        result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      }
      break
    }
    case 'rack_profile':
    case 'brep_rack': {
      const { id: _id, op, ...spec } = n
      const { model, curve, ...report } = callGeometryRust<{
        model: NurbsBrep | null
        curve: NurbsCurve
        pitchMm: number
        widthMm: number
        toothThicknessAtPitchMm: number
        toothCentersMm: number[]
      }>(op, spec)
      constructionReports[key] = { measurement: { operation: op, report } }
      if (op === 'rack_profile') result = { kind: 'curve', data: curve }
      else {
        if (!model) throw new Error('Missing extruded rack body')
        result = { kind: 'brep', data: model }
      }
      break
    }
    case 'finite_za_worm':
    case 'finite_za_wheel': {
      const { id: _id, op, ...spec } = n
      const { model, ...report } =
        op === 'finite_za_wheel' && resolveWheel
          ? resolveWheel(key, spec)
          : callGeometryRust<{ model: NurbsBrep; wallErrorUpperMm: number; solidGeometryCertified: boolean }>(op, spec)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'finite_external_thread':
    case 'finite_internal_thread': {
      const { id: _id, op, ...spec } = n
      const { model, ...report } = callGeometryRust<{
        model: NurbsBrep
        patchErrorUpperMm: number
        axialErrorBandUpperMm: number
        boundaryAgreement: boolean
        originalWallCount: number
      }>(op, spec)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'eccentric_bore_stock':
    case 'ring_bolt_stock':
    case 'ring_bolt_window':
    case 'external_spur_ratio':
    case 'internal_spur_ratio':
    case 'mounted_spur_ratio':
    case 'spur_tip_clearance':
    case 'spur_tooth_chord':
    case 'spur_tooth_thinning':
    case 'external_spur_backlash':
    case 'internal_spur_backlash':
    case 'spur_backlash_range':
    case 'spur_overlap_range':
    case 'spur_mounting_window':
    case 'planet_tip_separation':
    case 'spinner_layout_counts': {
      const { id: _id, input, op, ...options } = n
      const body = needBrep(input)
      const sourceKey = measuredGearSources.get(input) ?? input
      const gearSpec = (id: string) => {
        const gear = nodes.get(measuredGearSources.get(id) ?? id)
        if (gear?.op !== 'brep_gear') throw new Error('Spur gear inspection requires a brep_gear definition')
        return {
          module: gear.module,
          teeth: gear.teeth,
          pressure: gear.pressure_angle,
          helix: gear.helix_angle,
          herringbone: gear.herringbone,
          internal: gear.internal,
          clearance: gear.clearance,
          backlash: gear.backlash,
        }
      }
      const report = callGeometryRust<object>(op, {
        ...options,
        gear: gearSpec(sourceKey),
        ...('target_geometry' in options && { mate: gearSpec(options.target_geometry) }),
      })
      measuredGearSources.set(key, sourceKey)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: body }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Profile chains, sector edits and bore walls. */
export function buildProfileChain(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { nodes, needCurve, needSurface, needBrep, sharedStepFiles, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'compress_profile_curve':
    case 'compress_profile_segments':
    case 'compress_profile_chain':
    case 'orient_profile_chain':
    case 'restore_profile_partition':
    case 'assemble_open_profile':
    case 'assemble_closed_profile':
    case 'assemble_planar_profile':
    case 'orient_planar_profile':
    case 'assemble_projected_profile':
    case 'assemble_oblique_profile':
    case 'assemble_spatial_profile': {
      const { id: _id, op, input, ...parameters } = n
      const curves = [needCurve(input), ...('inputs' in parameters ? parameters.inputs.map(id => needCurve(id)) : [])]
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve }>(op, { ...parameters, curves })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'spatial_contour_sets_distance':
    case 'closest_spatial_contours':
    case 'inspect_spatial_clearances':
    case 'prove_spatial_clearance_along': {
      const { id: _id, op, input, ...parameters } = n
      const curves = [needCurve(input), ...('inputs' in parameters ? parameters.inputs.map(id => needCurve(id)) : [])]
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve }>(op, { ...parameters, curves })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'edit_profile_sector':
    case 'edit_closed_sector':
    case 'edit_tangent_sector':
    case 'repeat_profile_segment':
    case 'compress_rotated_segments':
    case 'compress_profile_sectors':
    case 'discover_profile_sectors':
    case 'restore_lossless_sector':
    case 'restore_bidirectional_sector': {
      const { id: _id, op, input, ...parameters } = n
      const curves = [needCurve(input), ...('inputs' in parameters ? parameters.inputs.map(id => needCurve(id)) : [])]
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve }>(op, { ...parameters, curves })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'piecewise_axis_radius':
    case 'cap_edge_pcurve': {
      const { id: _id, input, op, ...args } = n
      const surface = needSurface(input)
      const edge = 'target_geometry' in args ? { edge: needCurve(args.target_geometry) } : {}
      const report = callGeometryRust<object>(op, { ...args, surface, ...edge })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'bore_wall_faces':
    case 'transfer_cap_loop':
    case 'replace_bore_wall':
    case 'cut_bore_cylinder': {
      const { id: _id, input, op, ...args } = n
      const source = needBrep(input)
      const surface = 'target_geometry' in args ? { surface: needSurface(args.target_geometry) } : {}
      const { model, ...report } = callGeometryRust<{ model?: NurbsBrep }>(op, {
        ...args,
        model: source,
        ...surface,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model ?? source }
      break
    }
    case 'certified_profile_edit': {
      const { id: _id, input, inputs, loops, op, ...options } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve }>(op, {
        ...options,
        curves: [needCurve(input), ...inputs.map(needCurve)],
        loops: loops.map(wire => wire.map(needCurve)),
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'verified_gear_edit':
    case 'edited_gear_step': {
      const { id: _id, op, input, ...options } = n
      const gear = nodes.get(input)
      if (gear?.op !== 'brep_gear') throw new Error('Select a gear definition for tooth editing')
      const { model, step, ...report } = callGeometryRust<{ model: NurbsBrep; step: string | null }>(op, {
        ...options,
        module: gear.module,
        teeth: gear.teeth,
        height: gear.height,
        pressureAngle: gear.pressure_angle,
        helixAngle: gear.helix_angle,
        herringbone: gear.herringbone,
        bore: gear.bore,
        internal: gear.internal,
        rimWidth: gear.rim_width,
        clearance: gear.clearance,
        backlash: gear.backlash,
      })
      if (step) sharedStepFiles.set(key, step)
      constructionReports[key] = { measurement: { operation: op, report: step ? { ...report, step } : report } }
      result = { kind: 'brep', data: model, ...(step ? { stepText: step } : {}) }
      break
    }
    default:
      return undefined
  }
  return result
}
