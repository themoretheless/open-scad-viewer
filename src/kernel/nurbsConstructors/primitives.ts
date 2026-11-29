import { type NurbsCurve } from '../nurbsCurve'
import { type NurbsSurface } from '../nurbsSurface'
import { callNurbsRust } from '../geometry/nurbs'

/** Rational sphere surface; its poles are intentional parameter singularities. */
export const sphereNurbsSurface = (center: [number, number, number], radius: number): NurbsSurface =>
  callNurbsRust('surface_sphere', { center, radius })
/** Circular cylinder side, without caps. */
export const cylinderNurbsSurface = (center: [number, number, number], radius: number, height: number): NurbsSurface =>
  callNurbsRust('surface_cylinder', { center, radius, height })
/** Circular cone side, without a base cap; singular apex. */
export const coneNurbsSurface = (center: [number, number, number], radius: number, height: number): NurbsSurface =>
  callNurbsRust('surface_cone', { center, radius, height })
/** Bounded reverse Polish coordinate expressions; constants and results use model mm coordinates. */
export type NurbsFormulaToken = number | 't' | 'neg' | '+' | '-' | '*' | '/'
export const formulaNurbsCurve = (
  domain: [number, number],
  expressions: [NurbsFormulaToken[] | string, NurbsFormulaToken[] | string, NurbsFormulaToken[] | string],
): NurbsCurve => callNurbsRust('curve_formula', { domain, expressions })
export type NurbsSurfaceFormulaToken = Exclude<NurbsFormulaToken, 't'> | 'u' | 'v'
/** Two-variable rational coordinate formulas, converted algebraically on [0,1]^2. */
export const formulaNurbsSurface = (
  domain: [number, number, number, number],
  expressions: [
    NurbsSurfaceFormulaToken[] | string,
    NurbsSurfaceFormulaToken[] | string,
    NurbsSurfaceFormulaToken[] | string,
  ],
): NurbsSurface => callNurbsRust('surface_formula', { domain, expressions })
/** Natural tensor cubic interpolation of rectangular 2..11 site grids per axis. */
export const gridSplineNurbsSurface = (
  points: [number, number, number][][],
  parametersU: number[],
  parametersV: number[],
): NurbsSurface =>
  callNurbsRust('surface_grid_spline', { points, parameters_u: parametersU, parameters_v: parametersV })
export type NurbsCornerJets = [
  [[number, number, number], [number, number, number]],
  [[number, number, number], [number, number, number]],
]
/** Bicubic patch from normalized corner positions, u/v tangents and mixed uv jets. */
export const hermiteNurbsPatch = (
  corners: NurbsCornerJets,
  tangentU: NurbsCornerJets,
  tangentV: NurbsCornerJets,
  twist: NurbsCornerJets,
): NurbsSurface => callNurbsRust('surface_hermite_patch', { corners, tangent_u: tangentU, tangent_v: tangentV, twist })
/** Closed cubic site interpolation, repeated endpoint required; clamped knot encoding. */
export const closedSplineNurbsCurve = (points: [number, number, number][], parameters: number[]): NurbsCurve =>
  callNurbsRust('curve_closed_spline', { points, parameters })
/** Cubic interpolation with endpoint dP/dt tangents, normalized parameter domain. */
export const clampedSplineNurbsCurve = (
  points: [number, number, number][],
  parameters: number[],
  startTangent: [number, number, number],
  endTangent: [number, number, number],
): NurbsCurve =>
  callNurbsRust('curve_clamped_spline', { points, parameters, start_tangent: startTangent, end_tangent: endTangent })
/** Natural cubic interpolation through sites; normalized domain and zero endpoint second derivatives. */
export const naturalSplineNurbsCurve = (points: [number, number, number][], parameters: number[]): NurbsCurve =>
  callNurbsRust('curve_natural_spline', { points, parameters })
/** Cubic Hermite interpolation; tangents are dP/dt for authored parameters, output domain [0,1]. */
export const hermiteNurbsCurve = (
  points: [number, number, number][],
  tangents: [number, number, number][],
  parameters: number[],
): NurbsCurve => callNurbsRust('curve_hermite', { points, tangents, parameters })
export interface NurbsHelixApproximation {
  curve: NurbsCurve
  report: {
    spans: number
    budget: number
    realArithmeticErrorEstimate: number
    continuousBound: false
    roundingCertified: false
    method:
      | 'uniform-angle-cubic-Hermite-fourth-derivative-estimate'
      | 'uniform-abscissa-cubic-Hermite-fourth-derivative-estimate'
      | 'catenary-profile-Hermite-rational-revolution'
      | 'radial-ruled-helix-Hermite'
      | 'clothoid-Hermite-composite-Simpson'
      | 'profile-screw-helix-Hermite'
  }
}
/** Budget limits the ideal Hermite remainder estimate; binary64 rounding remains uncertified. */
export const approximateHelixNurbsCurve = (
  center: [number, number, number],
  radius: number,
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_helix', {
    center,
    radius,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })
/** Elliptical constant XY radii; the estimate excludes binary64 rounding. */
export const approximateEllipticHelixNurbsCurve = (
  center: [number, number, number],
  radiusX: number,
  radiusY: number,
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_elliptic_helix', {
    center,
    radius_x: radiusX,
    radius_y: radiusY,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })
/** Circular radius varies linearly between nonnegative endpoints; zero-radius apex allowed. */
export const approximateConicalHelixNurbsCurve = (
  center: [number, number, number],
  startRadius: number,
  endRadius: number,
  height: number,
  turns: number,
  phaseDegrees: number,
  maxDeviation: number,
): NurbsHelixApproximation =>
  callNurbsRust('curve_conical_helix', {
    center,
    start_radius: startRadius,
    end_radius: endRadius,
    height,
    turns,
    phase_degrees: phaseDegrees,
    max_deviation: maxDeviation,
  })
export const planeNurbsPatch = (
  origin: [number, number, number],
  axisU: [number, number, number],
  axisV: [number, number, number],
): NurbsSurface => callNurbsRust('surface_plane', { origin, axisU, axisV })
export const bilinearNurbsPatch = (
  corners: [[[number, number, number], [number, number, number]], [[number, number, number], [number, number, number]]],
): NurbsSurface => callNurbsRust('surface_bilinear', { corners })
/** Rational tensor-product Bezier surface; degree inferred from control net. */
export const bezierNurbsSurface = (points: [number, number, number][][], weights?: number[][]): NurbsSurface =>
  callNurbsRust('surface_bezier', { points, weights })
/** One rational Bezier span, degree inferred from 2..26 control points. */
export const bezierNurbsCurve = (points: [number, number, number][], weights?: number[]): NurbsCurve =>
  callNurbsRust('curve_bezier', { points, weights })
/** Clamped curves with exactly matching endpoints; degree elevation and C0 seams. */
export const miterNurbsProfileSections = (
  profiles: NurbsCurve[],
  points: [number, number, number][],
  normal: [number, number, number],
  miterLimit = 4,
  closed = false,
): NurbsCurve[][] =>
  callNurbsRust('curve_miter_sections', { profiles, points, normal, miter_limit: miterLimit, closed })
export const transitionPolylineNurbsCurve = (
  points: [number, number, number][],
  setback: number,
  closed = false,
): NurbsCurve => callNurbsRust('curve_transition_polyline', { points, setback, closed })
export const roundPolylineNurbsCurve = (
  points: [number, number, number][],
  radius: number,
  closed = false,
): NurbsCurve => callNurbsRust('curve_round_polyline', { points, radius, closed })
export const composeNurbsCurves = (curves: NurbsCurve[]): NurbsCurve => callNurbsRust('curve_compose', { curves })
export const lineNurbsCurve = (start: [number, number, number], end: [number, number, number]): NurbsCurve =>
  callNurbsRust('curve_line', { start, end })
/** Equal normalized parameter intervals per segment; closure repeats the first point. */
export const polylineNurbsCurve = (points: [number, number, number][], closed = false): NurbsCurve =>
  callNurbsRust('curve_polyline', { points, closed })
/** Start direction is the least-aligned Cartesian axis projected into the circle plane. */
export const circleNurbsCurve = (
  center: [number, number, number],
  normal: [number, number, number],
  radius: number,
): NurbsCurve => callNurbsRust('curve_circle', { center, normal, radius })
export const circleNurbsArc = (
  center: [number, number, number],
  normal: [number, number, number],
  radius: number,
  startDegrees: number,
  sweepDegrees: number,
): NurbsCurve => callNurbsRust('curve_circle_arc', { center, normal, radius, startDegrees, sweepDegrees })
/** Rational ellipse arc; axes are independent 3D radius vectors. Angles use degrees. */
export const ellipseNurbsArc = (
  center: [number, number, number],
  axisU: [number, number, number],
  axisV: [number, number, number],
  startDegrees = 0,
  sweepDegrees = 360,
): NurbsCurve => callNurbsRust('curve_ellipse_arc', { center, axisU, axisV, startDegrees, sweepDegrees })
/** Rational ellipsoid surface; poles are parameter singularities. */
export const ellipsoidNurbsSurface = (
  center: [number, number, number],
  radii: [number, number, number],
): NurbsSurface => callNurbsRust('surface_ellipsoid', { center, radii })
/** Ring torus surface with an elliptical tube; majorRadius must exceed radialRadius. */
export const torusNurbsSurface = (
  center: [number, number, number],
  majorRadius: number,
  radialRadius: number,
  axialRadius = radialRadius,
): NurbsSurface => callNurbsRust('surface_torus', { center, majorRadius, radialRadius, axialRadius })
/** Polynomial parabola; t is dimensionless and maps affinely from the curve parameter. */
export const parabolaNurbsCurve = (
  center: [number, number, number],
  axisU: [number, number, number],
  axisV: [number, number, number],
  start: number,
  end: number,
): NurbsCurve => callNurbsRust('curve_parabola', { center, axisU, axisV, start, end })
/** Rational hyperbola branch; its parameter is not affine in the analytic t. */
export const hyperbolaNurbsCurve = (
  center: [number, number, number],
  axisU: [number, number, number],
  axisV: [number, number, number],
  start: number,
  end: number,
): NurbsCurve => callNurbsRust('curve_hyperbola', { center, axisU, axisV, start, end })
export const ellipticCylinderNurbsSurface = (
  center: [number, number, number],
  radiusX: number,
  radiusY: number,
  height: number,
): NurbsSurface => callNurbsRust('surface_elliptic_cylinder', { center, radiusX, radiusY, height })
export const coneFrustumNurbsSurface = (
  center: [number, number, number],
  bottomRadius: number,
  topRadius: number,
  height: number,
): NurbsSurface => callNurbsRust('surface_cone_frustum', { center, bottomRadius, topRadius, height })
/** z=a*x²+b*x*y+c*y²+d*x+e*y+f in mm coordinates. */
export const quadraticNurbsPatch = (
  bounds: [number, number, number, number],
  coefficients: [number, number, number, number, number, number],
): NurbsSurface => callNurbsRust('surface_quadratic_patch', { bounds, coefficients })
/** Uncapped one-sheet hyperboloid; start/end bound the analytic hyperbolic parameter. */
export const hyperboloidOneSheetNurbsSurface = (
  center: [number, number, number],
  radii: [number, number, number],
  start: number,
  end: number,
): NurbsSurface => callNurbsRust('surface_hyperboloid_one_sheet', { center, radii, start, end })
/** One connected sheet; start >= 0. A zero start introduces a singular pole. */
export const hyperboloidTwoSheetNurbsSurface = (
  center: [number, number, number],
  radii: [number, number, number],
  start: number,
  end: number,
  lower = false,
): NurbsSurface => callNurbsRust('surface_hyperboloid_two_sheet', { center, radii, start, end, lower })
/** Power coefficients c[i][j] for z=sum(c[i][j]*x^i*y^j); exact basis conversion. */
export const polynomialGraphNurbsSurface = (
  bounds: [number, number, number, number],
  coefficients: number[][],
): NurbsSurface => callNurbsRust('surface_polynomial_graph', { bounds, coefficients })
/** XYZ power coefficients by increasing degree; output parameter is normalized to [0,1]. */
export const polynomialNurbsCurve = (domain: [number, number], coefficients: [number, number, number][]): NurbsCurve =>
  callNurbsRust('curve_polynomial_parametric', { domain, coefficients })
/** XYZ power coefficients c[i][j]; normalized output domains, degree <= 12 per direction. */
export const polynomialNurbsSurface = (
  domain: [number, number, number, number],
  coefficients: [number, number, number][][],
): NurbsSurface => callNurbsRust('surface_polynomial_parametric', { domain, coefficients })
/** Homogeneous XYZ/W power coefficients. Mixed-sign Bernstein weights are rejected. */
export const rationalPolynomialNurbsCurve = (
  domain: [number, number],
  coefficients: [number, number, number, number][],
): NurbsCurve => callNurbsRust('curve_rational_polynomial', { domain, coefficients })
/** Homogeneous XYZ/W power coefficients c[i][j]; conservative positive-weight admission. */
export const rationalPolynomialNurbsSurface = (
  domain: [number, number, number, number],
  coefficients: [number, number, number, number][][],
): NurbsSurface => callNurbsRust('surface_rational_polynomial', { domain, coefficients })
