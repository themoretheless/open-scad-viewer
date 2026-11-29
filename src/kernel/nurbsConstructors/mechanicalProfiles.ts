import { type NurbsCurve } from '../nurbsCurve'
import { type NurbsSurface } from '../nurbsSurface'
import { callNurbsRust } from '../geometry/nurbs'
import { type NurbsHelixApproximation } from './primitives'
import { type FramedSweepResult } from './loftAndEditing'

export const approximateVariablePitchHelixNurbsCurve = (
  center: [number, number, number],
  radius: number,
  height: number,
  turns: number,
  startPitch: number,
  endPitch: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_variable_pitch_helix', {
    center,
    radius,
    height,
    turns,
    start_pitch: startPitch,
    end_pitch: endPitch,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })

export const approximateInvoluteNurbsCurve = (
  center: [number, number, number],
  radius: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_involute', {
    center,
    radius,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })

export const approximateLogarithmicSpiralNurbsCurve = (
  center: [number, number, number],
  radius: number,
  growth: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_logarithmic_spiral', {
    center,
    radius,
    growth,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })

export const approximateLissajousNurbsCurve = (
  center: [number, number, number],
  amplitudes: [number, number, number],
  frequencies: [number, number, number],
  phasesDegrees: [number, number, number],
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_lissajous', {
    center,
    amplitudes,
    frequencies,
    phases_degrees: phasesDegrees,
    max_deviation: maxDeviation,
  })

export const approximateTrochoidNurbsCurve = (
  center: [number, number, number],
  rollingRadius: number,
  tracingRadius: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_trochoid', {
    center,
    rolling_radius: rollingRadius,
    tracing_radius: tracingRadius,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })
export const approximateCycloidNurbsCurve = (
  center: [number, number, number],
  radius: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_cycloid', {
    center,
    radius,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })

export const approximateEpicycloidNurbsCurve = (
  center: [number, number, number],
  fixedRadius: number,
  rollingRadius: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_epicycloid', {
    center,
    fixed_radius: fixedRadius,
    rolling_radius: rollingRadius,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })

export const approximateHypocycloidNurbsCurve = (
  center: [number, number, number],
  fixedRadius: number,
  rollingRadius: number,
  startRadians: number,
  endRadians: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_hypocycloid', {
    center,
    fixed_radius: fixedRadius,
    rolling_radius: rollingRadius,
    start_radians: startRadians,
    end_radians: endRadians,
    max_deviation: maxDeviation,
  })

export const approximateArchimedeanSpiralNurbsCurve = (
  center: [number, number, number],
  startRadius: number,
  endRadius: number,
  startDegrees: number,
  endDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_archimedean_spiral', {
    center,
    start_radius: startRadius,
    end_radius: endRadius,
    start_degrees: startDegrees,
    end_degrees: endDegrees,
    max_deviation: maxDeviation,
  })

export const approximateCatenaryNurbsCurve = (
  center: [number, number, number],
  scale: number,
  startX: number,
  endX: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_catenary', { center, scale, start_x: startX, end_x: endX, max_deviation: maxDeviation })

export const superellipsoidPatches = (
  center: [number, number, number],
  radii: [number, number, number],
  exponents: [number, number],
  tolerance: number,
  maxCells: number,
): {
  patches: NurbsSurface[]
  report: {
    cells: number
    subdivisions: number
    analyticInterpolationEstimateMm: number
    roundingCertified: false
    continuousBound: false
    stop: 'analyticEstimateReached' | 'cellBudget'
    domains: { signs: number[]; domain: number[][] }[]
  }
} => callNurbsRust('superellipsoid_patches', { center, radii, exponents, tolerance, max_cells: maxCells })

export const corrugatedBellows = (
  center: [number, number, number],
  meanRadius: number,
  amplitude: number,
  height: number,
  radialThickness: number,
  periods: number,
): NurbsSurface[] =>
  callNurbsRust('corrugated_bellows', {
    center,
    mean_radius: meanRadius,
    amplitude,
    height,
    radial_thickness: radialThickness,
    periods,
  })

export const opticalDome = (
  center: [number, number, number],
  baseAxes: [number, number],
  height: number,
): NurbsSurface => callNurbsRust('optical_dome', { center, base_axes: baseAxes, height })
export const opticalLens = (
  center: [number, number, number],
  baseAxes: [number, number],
  sags: [number, number],
  vertexThickness: number,
): NurbsSurface[] =>
  callNurbsRust('optical_lens', { center, base_axes: baseAxes, sags, vertex_thickness: vertexThickness })

export const cubicWaveNurbsSurface = (
  origin: [number, number, number],
  width: number,
  length: number,
  amplitude: number,
  periods: number,
): NurbsSurface => callNurbsRust('cubic_wave_surface', { origin, width, length, amplitude, periods })

export interface NurbsCatenoidApproximation {
  surface: NurbsSurface
  report: NurbsHelixApproximation['report']
}
export const approximateCatenoidNurbsSurface = (
  center: [number, number, number],
  scale: number,
  startZ: number,
  endZ: number,
  maxDeviation: number,
): NurbsCatenoidApproximation =>
  callNurbsRust('surface_catenoid', { center, scale, start_z: startZ, end_z: endZ, max_deviation: maxDeviation })

export interface NurbsHelicoidApproximation {
  surface: NurbsSurface
  report: NurbsHelixApproximation['report']
}
export const approximateHelicoidNurbsSurface = (
  center: [number, number, number],
  innerRadius: number,
  outerRadius: number,
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelicoidApproximation =>
  callNurbsRust('surface_helicoid', {
    center,
    inner_radius: innerRadius,
    outer_radius: outerRadius,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })

export const approximateToroidalSpiralNurbsCurve = (
  center: [number, number, number],
  majorRadius: number,
  minorRadius: number,
  majorTurns: number,
  minorTurns: number,
  majorPhaseDegrees: number,
  minorPhaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_toroidal_spiral', {
    center,
    major_radius: majorRadius,
    minor_radius: minorRadius,
    major_turns: majorTurns,
    minor_turns: minorTurns,
    major_phase_degrees: majorPhaseDegrees,
    minor_phase_degrees: minorPhaseDegrees,
    max_deviation: maxDeviation,
  })
export const approximateTorusKnotNurbsCurve = (
  center: [number, number, number],
  majorRadius: number,
  minorRadius: number,
  p: number,
  q: number,
  majorPhaseDegrees: number,
  minorPhaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_torus_knot', {
    center,
    major_radius: majorRadius,
    minor_radius: minorRadius,
    p,
    q,
    major_phase_degrees: majorPhaseDegrees,
    minor_phase_degrees: minorPhaseDegrees,
    max_deviation: maxDeviation,
  })

export const extrudeNurbsCurvePatches = (curve: NurbsCurve, vector: [number, number, number]): NurbsSurface[] =>
  callNurbsRust('surface_extrude_patches', { curve, vector })

export const approximateSphericalSpiralNurbsCurve = (
  center: [number, number, number],
  radius: number,
  longitudeTurns: number,
  latitudeTurns: number,
  longitudePhaseDegrees: number,
  latitudePhaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_spherical_spiral', {
    center,
    radius,
    longitude_turns: longitudeTurns,
    latitude_turns: latitudeTurns,
    longitude_phase_degrees: longitudePhaseDegrees,
    latitude_phase_degrees: latitudePhaseDegrees,
    max_deviation: maxDeviation,
  })

export interface NurbsClothoidApproximation {
  curve: NurbsCurve
  report: NurbsHelixApproximation['report'] & {
    quadratureIntervals: number
    quadratureErrorEstimate: number
    hermiteErrorEstimate: number
  }
}
export const approximateClothoidNurbsCurve = (
  center: [number, number, number],
  length: number,
  startCurvature: number,
  endCurvature: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsClothoidApproximation =>
  callNurbsRust('curve_clothoid', {
    center,
    length,
    start_curvature: startCurvature,
    end_curvature: endCurvature,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })

export interface NurbsScrewApproximation {
  patches: NurbsSurface[]
  report: NurbsHelixApproximation['report']
}
export const approximateScrewNurbsSurfaces = (
  profile: NurbsCurve,
  origin: [number, number, number],
  axis: [number, number, number],
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsScrewApproximation =>
  callNurbsRust('surface_screw', {
    profile,
    origin,
    axis,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })

export interface NurbsCatenoidPatchesApproximation {
  patches: NurbsSurface[]
  report: NurbsHelixApproximation['report']
}
export const approximateCatenoidNurbsPatches = (
  center: [number, number, number],
  scale: number,
  startZ: number,
  endZ: number,
  maxDeviation: number,
): NurbsCatenoidPatchesApproximation =>
  callNurbsRust('surface_catenoid_patches', {
    center,
    scale,
    start_z: startZ,
    end_z: endZ,
    max_deviation: maxDeviation,
  })

/** Circular authored stations, with sampled frame refinement only. */
export const checkedPipeNurbsSurface = (
  path: NurbsCurve,
  radius: number,
  normal: [number, number, number],
  sections: number,
  maxDeviation: number,
): FramedSweepResult => callNurbsRust('surface_pipe', { path, radius, normal, sections, max_deviation: maxDeviation })

export const checkedVariablePipeNurbsSurface = (
  path: NurbsCurve,
  radius: NurbsCurve,
  normal: [number, number, number],
  sections: number,
  maxDeviation: number,
): FramedSweepResult =>
  callNurbsRust('surface_variable_pipe', { path, radius, normal, sections, max_deviation: maxDeviation })

export interface NurbsHelicoidPatchesApproximation {
  patches: NurbsSurface[]
  report: NurbsHelixApproximation['report']
}
export const approximateHelicoidNurbsPatches = (
  center: [number, number, number],
  innerRadius: number,
  outerRadius: number,
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelicoidPatchesApproximation =>
  callNurbsRust('surface_helicoid_patches', {
    center,
    inner_radius: innerRadius,
    outer_radius: outerRadius,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })

export const checkedRibbonNurbsSurface = (
  path: NurbsCurve,
  width: NurbsCurve,
  normal: [number, number, number],
  sections: number,
  maxDeviation: number,
): FramedSweepResult => callNurbsRust('surface_ribbon', { path, width, normal, sections, max_deviation: maxDeviation })

export interface NurbsCircleSection {
  center: [number, number, number]
  normal: [number, number, number]
  seam: [number, number, number]
  radius: number
}
export const circleTransitionNurbsSurface = (start: NurbsCircleSection, end: NurbsCircleSection): NurbsSurface =>
  callNurbsRust('surface_circle_transition', {
    start_center: start.center,
    start_normal: start.normal,
    start_seam: start.seam,
    start_radius: start.radius,
    end_center: end.center,
    end_normal: end.normal,
    end_seam: end.seam,
    end_radius: end.radius,
  })

export interface NurbsEllipseSection {
  center: [number, number, number]
  axisU: [number, number, number]
  axisV: [number, number, number]
}
export const ellipseTransitionNurbsSurface = (start: NurbsEllipseSection, end: NurbsEllipseSection): NurbsSurface =>
  callNurbsRust('surface_ellipse_transition', {
    start_center: start.center,
    start_axis_u: start.axisU,
    start_axis_v: start.axisV,
    end_center: end.center,
    end_axis_u: end.axisU,
    end_axis_v: end.axisV,
  })

export interface NurbsRectangleSection {
  center: [number, number, number]
  axisU: [number, number, number]
  axisV: [number, number, number]
}
export const circleRectangleTransitionNurbsPatches = (
  circle: NurbsCircleSection,
  rectangle: NurbsRectangleSection,
): NurbsSurface[] =>
  callNurbsRust('surface_circle_rectangle_transition', {
    circle_center: circle.center,
    circle_normal: circle.normal,
    circle_seam: circle.seam,
    circle_radius: circle.radius,
    rectangle_center: rectangle.center,
    rectangle_axis_u: rectangle.axisU,
    rectangle_axis_v: rectangle.axisV,
  })
