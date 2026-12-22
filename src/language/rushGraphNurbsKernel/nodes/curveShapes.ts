import type { Value } from '../../rushGraphNurbsKernel'
import {
  approximateArchimedeanSpiralNurbsCurve,
  approximateCatenaryNurbsCurve,
  approximateCatenoidNurbsPatches,
  approximateCatenoidNurbsSurface,
  cubicWaveNurbsSurface,
  opticalDome,
  corrugatedBellows,
  superellipsoidPatches,
  opticalLens,
  approximateClothoidNurbsCurve,
  approximateConicalHelixNurbsCurve,
  approximateCycloidNurbsCurve,
  approximateEllipticHelixNurbsCurve,
  approximateEpicycloidNurbsCurve,
  approximateHelicoidNurbsPatches,
  approximateHelicoidNurbsSurface,
  approximateHelixNurbsCurve,
  approximateHypocycloidNurbsCurve,
  approximateInvoluteNurbsCurve,
  approximateLissajousNurbsCurve,
  approximateLogarithmicSpiralNurbsCurve,
  approximateSphericalSpiralNurbsCurve,
  approximateToroidalSpiralNurbsCurve,
  approximateTorusKnotNurbsCurve,
  approximateTrochoidNurbsCurve,
  approximateVariablePitchHelixNurbsCurve,
  circleRectangleTransitionNurbsPatches,
  circleTransitionNurbsSurface,
  ellipseTransitionNurbsSurface,
  hermiteNurbsCurve,
  naturalSplineNurbsCurve,
} from '../../../kernel/nurbsConstructors'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Splines, spirals, knots and rolling curves. */
export function buildAnalyticCurve(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'natural_spline_curve':
      result = { kind: 'curve', data: naturalSplineNurbsCurve(n.points, n.parameters) }
      break
    case 'hermite_curve':
      result = { kind: 'curve', data: hermiteNurbsCurve(n.points, n.tangents, n.parameters) }
      break
    case 'clothoid_curve': {
      const approximation = approximateClothoidNurbsCurve(
        n.center,
        n.length,
        n.start_curvature,
        n.end_curvature,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'spherical_spiral_curve': {
      const approximation = approximateSphericalSpiralNurbsCurve(
        n.center,
        n.radius,
        n.longitude_turns,
        n.latitude_turns,
        n.longitude_phase_degrees,
        n.latitude_phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'toroidal_spiral_curve': {
      const approximation = approximateToroidalSpiralNurbsCurve(
        n.center,
        n.major_radius,
        n.minor_radius,
        n.major_turns,
        n.minor_turns,
        n.major_phase_degrees,
        n.minor_phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'torus_knot_curve': {
      const approximation = approximateTorusKnotNurbsCurve(
        n.center,
        n.major_radius,
        n.minor_radius,
        n.p,
        n.q,
        n.major_phase_degrees,
        n.minor_phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'catenary_curve': {
      const approximation = approximateCatenaryNurbsCurve(n.center, n.scale, n.start_x, n.end_x, n.max_deviation)
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'archimedean_spiral_curve': {
      const approximation = approximateArchimedeanSpiralNurbsCurve(
        n.center,
        n.start_radius,
        n.end_radius,
        n.start_degrees,
        n.end_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'epicycloid_curve': {
      const approximation = approximateEpicycloidNurbsCurve(
        n.center,
        n.fixed_radius,
        n.rolling_radius,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'hypocycloid_curve': {
      const approximation = approximateHypocycloidNurbsCurve(
        n.center,
        n.fixed_radius,
        n.rolling_radius,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'trochoid_curve': {
      const approximation = approximateTrochoidNurbsCurve(
        n.center,
        n.rolling_radius,
        n.tracing_radius,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Cycloids, involutes and helices. */
export function buildHelixCurve(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'cycloid_curve': {
      const approximation = approximateCycloidNurbsCurve(
        n.center,
        n.radius,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'lissajous_curve': {
      const approximation = approximateLissajousNurbsCurve(
        n.center,
        n.amplitudes,
        n.frequencies,
        n.phases_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'logarithmic_spiral_curve': {
      const approximation = approximateLogarithmicSpiralNurbsCurve(
        n.center,
        n.radius,
        n.growth,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'involute_curve': {
      const approximation = approximateInvoluteNurbsCurve(
        n.center,
        n.radius,
        (n.start_degrees * Math.PI) / 180,
        (n.end_degrees * Math.PI) / 180,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'helix_curve': {
      const approximation = approximateHelixNurbsCurve(
        n.center,
        n.radius,
        n.height,
        n.turns,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'elliptic_helix_curve': {
      const approximation = approximateEllipticHelixNurbsCurve(
        n.center,
        n.radius_x,
        n.radius_y,
        n.height,
        n.turns,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'variable_pitch_helix_curve': {
      const approximation = approximateVariablePitchHelixNurbsCurve(
        n.center,
        n.radius,
        n.height,
        n.turns,
        n.start_pitch,
        n.end_pitch,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    case 'conical_helix_curve': {
      const approximation = approximateConicalHelixNurbsCurve(
        n.center,
        n.start_radius,
        n.end_radius,
        n.height,
        n.turns,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'curve', data: approximation.curve }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Helicoids, catenoids, transitions and optical shapes. */
export function buildShapedSurface(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'helicoid_patches': {
      const approximation = approximateHelicoidNurbsPatches(
        n.center,
        n.inner_radius,
        n.outer_radius,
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
    case 'circle_rectangle_transition': {
      const patches = circleRectangleTransitionNurbsPatches(
        { center: n.circle_center, normal: n.circle_normal, seam: n.circle_seam, radius: n.circle_radius },
        { center: n.rectangle_center, axisU: n.rectangle_axis_u, axisV: n.rectangle_axis_v },
      )
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'ellipse_transition_surface':
      result = {
        kind: 'surface',
        data: ellipseTransitionNurbsSurface(
          { center: n.start_center, axisU: n.start_axis_u, axisV: n.start_axis_v },
          { center: n.end_center, axisU: n.end_axis_u, axisV: n.end_axis_v },
        ),
      }
      break
    case 'circle_transition_surface':
      result = {
        kind: 'surface',
        data: circleTransitionNurbsSurface(
          { center: n.start_center, normal: n.start_normal, seam: n.start_seam, radius: n.start_radius },
          { center: n.end_center, normal: n.end_normal, seam: n.end_seam, radius: n.end_radius },
        ),
      }
      break
    case 'helicoid_surface': {
      const approximation = approximateHelicoidNurbsSurface(
        n.center,
        n.inner_radius,
        n.outer_radius,
        n.height,
        n.turns,
        n.phase_degrees,
        n.max_deviation,
      )
      constructionReports[key] = approximation.report
      result = { kind: 'surface', data: approximation.surface }
      break
    }
    case 'catenoid_patches': {
      const approximation = approximateCatenoidNurbsPatches(n.center, n.scale, n.start_z, n.end_z, n.max_deviation)
      constructionReports[key] = approximation.report
      result = {
        kind: 'patches',
        data: { patches: approximation.patches, faceIds: approximation.patches.map((_, i) => i) },
      }
      break
    }
    case 'superellipsoid_patches': {
      const { patches, report } = superellipsoidPatches(n.center, n.radii, n.exponents, n.tolerance, n.max_cells)
      constructionReports[key] = report
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'corrugated_bellows': {
      const patches = corrugatedBellows(n.center, n.mean_radius, n.amplitude, n.height, n.radial_thickness, n.periods)
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'optical_dome':
      result = { kind: 'surface', data: opticalDome(n.center, n.base_axes, n.height) }
      break
    case 'optical_lens': {
      const patches = opticalLens(n.center, n.base_axes, n.sags, n.vertex_thickness)
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'cubic_wave_surface':
      result = {
        kind: 'surface',
        data: cubicWaveNurbsSurface(n.origin, n.width, n.length, n.amplitude, n.periods),
      }
      break
    case 'catenoid_surface': {
      const approximation = approximateCatenoidNurbsSurface(n.center, n.scale, n.start_z, n.end_z, n.max_deviation)
      constructionReports[key] = approximation.report
      result = { kind: 'surface', data: approximation.surface }
      break
    }
    default:
      return undefined
  }
  return result
}
