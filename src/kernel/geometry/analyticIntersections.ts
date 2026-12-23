import { callGeometryRust } from './kernel'
import type { NurbsBrep } from './brep'
import type { IntersectionOptions, IntersectionReport, IntersectionSurfaceTrace } from './intersections'
import type { Vec3 } from './math3d'
import type { NurbsCurve } from '../nurbsCurve'

/** One canonical sphere patch's share of the lifted intersection circle in that patch's UV. */ export interface SpherePatchCircleLift {
  patch: number
  arcs: NurbsCurve[]
}
export type SphereSphereIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      firstUv: SpherePatchCircleLift[]
      secondUv: SpherePatchCircleLift[]
      maxSampleResidual: number
    }
  | {
      kind: 'point'
      contact: 'tangent'
      multiplicity: 2
      relation: 'external' | 'first_inside_second' | 'second_inside_first'
      point: Vec3
      firstUv: PatchPointLift[]
      secondUv: PatchPointLift[]
      maxSampleResidual: number
    }
/** Sphere sections preserve the original stereographic or pole charts. A double
 * point needs a shared separating plane for external tangency or a separating
 * sphere for internal tangency. Inspect unresolved for ambiguous cases. */
export const intersectSphereSphere = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<SphereSphereIntersection> =>
  callGeometryRust('brep_intersect_sphere_sphere', { first, second, options })

/** One cylinder face's share of an intersection circle in that face's UV: an iso-v parallel, iso-u ruling, rational conic lift or cap arc. */ export interface CylinderPatchCurveLift {
  patch: number
  arcs: NurbsCurve[]
}
/** Certified traced loop of an off-axis analytic pair: NURBS pieces whose distance to both surfaces is bounded by distanceBound; complete certifies the loop set. Per-operand UV lifts ride alongside. */
export interface TracedIntersectionLoop {
  kind: 'traced'
  pieces: NurbsCurve[]
  distanceBound: number
  spans: number
  complete: boolean
  liftDeviation: number
}
/** The wall owns either a disk preimage or both seam preimages.
 * The sphere may include complete collapsed edges at a pole. */
interface SphereWallPoint {
  kind: 'point'
  point: Vec3
  contact: 'tangent' | 'apex'
  multiplicity: 2
  relation: 'external' | 'first_inside_second'
  /** `apex`: the singular point of a true cone, lifted to whole collapsed patch edges. */
  site: 'side' | 'cap' | 'apex'
  sphereUv: PatchPointLift[]
  maxSampleResidual: number
}

export type SphereCylinderIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      sphereUv: SpherePatchCircleLift[]
      cylinderUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | (TracedIntersectionLoop & { sphereUv: unknown[]; cylinderUv: unknown[] })
  | (SphereWallPoint & { cylinderUv: PatchPointLift[] })
/** Finite cylinder and sphere. Coaxial cuts give circles, off-axis crossings
 * give certified traces, and isolated support can give a double point.
 * Inconclusive tangencies and ambiguous rim contacts stay unresolved. */
export const intersectSphereCylinder = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<SphereCylinderIntersection> =>
  callGeometryRust('brep_intersect_sphere_cylinder', { first, second, options })

export type CylinderCylinderIntersection = {
  kind: 'line'
  curve: NurbsCurve
  start: Vec3
  end: Vec3
  direction: Vec3
  contact: 'transverse' | 'boundary'
  firstUv: CylinderPatchCurveLift[]
  secondUv: CylinderPatchCurveLift[]
  maxSampleResidual: number
}
/** Analytic cylinder/cylinder for the canonical solids with parallel axes only (coaxial included; rigid affine placements admitted). Non-canonical operands and clearly non-parallel pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); near-parallel or near-coaxial offsets inside the recognition band report near_coincidence, never forced. A transverse parallel pair yields two exact straight rulings (degree-1 lines from the planar circle/circle section) clipped by both finite heights, with per-patch iso-u lifts on both side walls (seam rulings duplicated on both adjacent patches); clip endpoints sit on cap planes, so contact is 'boundary', and a band-thin clip degenerates to tangency_or_multiple_root. External/internal tangencies, the coaxial equal-radius coincident band and stacked cap-plane coincidences stay unresolved — tangent contacts are never guessed; coaxial unequal radii without a coincident cap plane resolve empty. Never authorizes topology changes. */
export const intersectCylinderCylinder = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<CylinderCylinderIntersection> =>
  callGeometryRust('brep_intersect_cylinder_cylinder', { first, second, options })

export interface RevolutionWallIntersection {
  kind: 'traced'
  pieces: NurbsCurve[]
  spans: number
  complete: true
  distanceBound: number
  liftDeviation: number
  firstUv: CylinderPatchCurveLift[]
  secondUv: CylinderPatchCurveLift[]
}

/** Transverse loops between two finite circular walls. Requires the matching
 * CAD kernel. Inconclusive cap clearance, lift or coverage returns unresolved. */
export const intersectRevolutionWalls = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<RevolutionWallIntersection> =>
  callGeometryRust('brep_intersect_revolution_walls', { first, second, options })

/** One plane patch's share of a lifted intersection curve in that patch's UV (exact rational arcs in the unit square). */ export interface PlanePatchCurveLift {
  patch: number
  arcs: NurbsCurve[]
}
/** On a collapsed edge every parameter from uv to endUv maps to one point. */
export interface PatchPointLift {
  patch: number
  uv: [number, number]
  endUv: [number, number] | null
}
interface PlaneSupportPoint {
  kind: 'point'
  contact: 'tangent'
  multiplicity: 2
  point: Vec3
  planeUv: [number, number]
  maxSampleResidual: number
}
export type PlaneSphereIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      sphereUv: SpherePatchCircleLift[]
      maxSampleResidual: number
    }
  | (PlaneSupportPoint & { sphereUv: PatchPointLift[] })
/** A double support point includes the preimages on all incident sphere charts.
 * A crossing circle can be clipped to the finite plane. Inconclusive support and
 * boundary cases stay in unresolved. No result authorizes topology changes. */
export const intersectPlaneSphere = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<PlaneSphereIntersection> =>
  callGeometryRust('brep_intersect_plane_sphere', { first, second, options })

export type PlaneCylinderIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      cylinderUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | {
      kind: 'line'
      curve: NurbsCurve
      start: Vec3
      end: Vec3
      direction: Vec3
      contact: 'transverse' | 'boundary' | 'tangent'
      /** Pinned earlier kernels omit the multiplicity on simple lines. */
      multiplicity?: 1 | 2
      planeUv: PlanePatchCurveLift[]
      cylinderUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | {
      kind: 'ellipse'
      curve: NurbsCurve
      center: Vec3
      semiMajor: number
      semiMinor: number
      major: Vec3
      minor: Vec3
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      cylinderUv: CylinderPatchCurveLift[] | null
      maxSampleResidual: number
    }
/** Intersect a finite rectangular plane with a cylinder side. An exact repeated root on the stored patches
 * can return one tangent generator with two lifts at a seam. Circle and ellipse sections are clipped to the
 * patch and height limits. Ellipse side lifts are rational quartics in world-parameter order. A null
 * lift indicates an incomplete side check within the specified limits. Coincident caps and ambiguous boundary touches remain unresolved. */
export const intersectPlaneCylinder = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<PlaneCylinderIntersection> =>
  callGeometryRust('brep_intersect_plane_cylinder', { first, second, options })

export type SphereConeIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      sphereUv: SpherePatchCircleLift[]
      coneUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | (TracedIntersectionLoop & { sphereUv: unknown[]; coneUv: unknown[] })
  | (SphereWallPoint & { coneUv: PatchPointLift[] })
/** Finite cone and sphere. Coaxial cuts give circles, off-axis crossings
 * give certified traces, and isolated support can give a double point.
 * Inconclusive tangencies and ambiguous rim contacts stay unresolved. */
export const intersectSphereCone = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<SphereConeIntersection> =>
  callGeometryRust('brep_intersect_sphere_cone', { first, second, options })

export type ConeConeIntersection = {
  kind: 'circle'
  curve: NurbsCurve
  center: Vec3
  radius: number
  normal: Vec3
  firstUv: CylinderPatchCurveLift[]
  secondUv: CylinderPatchCurveLift[]
  maxSampleResidual: number
}
/** Analytic cone/cone (frustum) for the canonical solids in the coaxial configuration only (axes parallel and coincident, either orientation — apex-to-apex and base-to-base anti-axial pairs included; rigid affine placements admitted; true-apex cones admitted, an equal-radius frustum is a cylinder and is refused). Non-canonical operands and clearly non-parallel or off-axis pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); recognition-scale tilts and offsets report near_coincidence, never forced coaxial. In the shared axial coordinate the side contact solves one linear equation rho_1(s) == rho_2(s): different tapers yield at most one exact circle of radius rho(s*) when s* is certified strictly inside both height ranges (a root clipped by either finite height is honestly absent), with iso-v lifts on all four side patches of both cones; equal-taper profiles coincident over the overlap report coincident_trim (never a surface), clearly distinct profiles resolve empty, and equality at a single ring plane only stays tangency_or_multiple_root. A root within the band of any ring plane (rim contact), a radius collapsing into the band (apex meeting) and any two ring planes coinciding within the band (rim/rim, rim-on-cap, apex-on-cap) stay tangency_or_multiple_root — tangent contacts are never guessed circles. Never authorizes topology changes. */
export const intersectConeCone = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<ConeConeIntersection> => callGeometryRust('brep_intersect_cone_cone', { first, second, options })

export type PlaneConeIntersection =
  | {
      kind: 'point'
      point: Vec3
      planeUv: [number, number]
      coneUv: CylinderPatchCurveLift[]
      contact: 'apex'
      multiplicity: 2
      maxSampleResidual: number
    }
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      coneUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | {
      kind: 'line'
      curve: NurbsCurve
      start: Vec3
      end: Vec3
      direction: Vec3
      contact: 'transverse' | 'boundary' | 'tangent'
      /** Pinned earlier kernels omit the multiplicity on simple lines. */
      multiplicity?: 1 | 2
      planeUv: PlanePatchCurveLift[]
      coneUv: CylinderPatchCurveLift[]
      maxSampleResidual: number
    }
  | {
      kind: 'ellipse'
      curve: NurbsCurve
      center: Vec3
      semiMajor: number
      semiMinor: number
      major: Vec3
      minor: Vec3
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      coneUv: CylinderPatchCurveLift[] | null
      maxSampleResidual: number
    }
  | {
      kind: 'parabola'
      curve: NurbsCurve
      vertex: Vec3
      direction: Vec3
      focalLength: number
      normal: Vec3
      planeUv: PlanePatchCurveLift[]
      coneUv: CylinderPatchCurveLift[] | null
      maxSampleResidual: number
    }
  | {
      kind: 'hyperbola'
      curve: NurbsCurve
      center: Vec3
      semiTransverse: number
      semiConjugate: number
      transverse: Vec3
      conjugate: Vec3
      normal: Vec3
      planeUv: PlanePatchCurveLift[]
      coneUv: CylinderPatchCurveLift[] | null
      maxSampleResidual: number
    }
/** Intersect a finite rectangular plane with the side of a frustum or cone. Generator sections use a
 * common 3D and UV parameter. For an isolated apex, coneUv describes the four collapsed end edges.
 * Oblique conics have rational quartic side lifts in world-parameter order when every span passes
 * its correspondence check within the specified limits. Otherwise coneUv is null.
 * Cap chords are outside this query. Inspect unresolved regions before using the result. */
export const intersectPlaneCone = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<PlaneConeIntersection> =>
  callGeometryRust('brep_intersect_plane_cone', { first, second, options })

/** One torus face's share of an intersection circle in that face's UV: transverse iso-lines or two rational lifts of a double parallel on the same world interval. */ export interface TorusPatchCurveLift {
  patch: number
  arcs: NurbsCurve[]
}
export type PlaneTorusIntersection =
  | {
      kind: 'circle'
      /** Prior published kernels omit both fields for transverse circles. */
      contact?: 'transverse' | 'tangent'
      multiplicity?: 1 | 2
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      full: boolean
      planeUv: PlanePatchCurveLift[]
      torusUv: TorusPatchCurveLift[]
      /** Crossings of the two Villarceau circles on this arc, where the plane
       * touches the torus. Prior published kernels omit the field. */
      singularPoints?: Vec3[]
      maxSampleResidual: number
    }
  | (PlaneSupportPoint & { torusUv: PatchPointLift[] })
  | (TracedIntersectionLoop & {
      /** False for an arc cut at the rectangle's edges. Prior published kernels
       * omit the field and list closed loops only. */
      closed?: boolean
      planeUv: PlanePatchCurveLift[]
      torusUv: TorusPatchCurveLift[]
    })
/** A finite rectangle against a ring torus. Exact support gives an isolated point
 * or a double parallel with both seam charts. Other axial sections are transverse
 * parallels or meridians. Oblique and offset crossings are traced closed loops.
 * Villarceau planes give two exact circles. Every section is clipped by the
 * rectangle. Other singular levels, and curves touching an edge or passing
 * through a corner, stay unresolved. */
export const intersectPlaneTorus = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<PlaneTorusIntersection> =>
  callGeometryRust('brep_intersect_plane_torus', { first, second, options })

export type SphereTorusIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      sphereUv: SpherePatchCircleLift[]
      torusUv: TorusPatchCurveLift[]
      maxSampleResidual: number
    }
  | (TracedIntersectionLoop & { sphereUv: unknown[]; torusUv: unknown[] })
/** Analytic sphere/torus for the canonical solids in the axial configuration only (sphere center certified on the torus axis; rigid affine placements admitted; strict ring torus R-r>=1e-5 — the constructor refuses horn and spindle tori). Non-canonical operands and clearly off-axis pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); near-axial offsets report near_coincidence. In the meridian half-plane the section is circle/circle: two distinct roots revolve into two exact circles (radius rho*, height z*) with iso-v torus lifts at the exact rational-arc v parameter and per-patch stereographic sphere lifts; the meridian tangencies (double roots, external d==r_t+r_s or internal d==|r_t-r_s|) and the pole-collapse guard stay tangency_or_multiple_root — tangent contacts are never guessed circles; provably separate or contained meridian circles resolve empty. Never authorizes topology changes. */
export const intersectSphereTorus = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<SphereTorusIntersection> =>
  callGeometryRust('brep_intersect_sphere_torus', { first, second, options })

export type CylinderTorusIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      cylinderUv: CylinderPatchCurveLift[]
      torusUv: TorusPatchCurveLift[]
      maxSampleResidual: number
    }
  | (TracedIntersectionLoop & { cylinderUv: unknown[]; torusUv: unknown[] })
/** Analytic cylinder/torus for the canonical solids in the coaxial configuration only (the cylinder axis certified coincident with the torus axis; rigid affine placements admitted; strict ring torus R-r>=1e-5 — the constructor refuses horn and spindle tori). Non-canonical operands and clearly tilted or off-axis pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); recognition-scale tilts and near-coaxial offsets report near_coincidence, never forced coaxial. In the meridian half-plane the cylinder side is the line rho=R_c against the torus circle (rho-R)^2+z^2=r^2: a provable miss resolves empty, the tangent line (|R_c-R|==r, double root at z=0) stays tangency_or_multiple_root, and otherwise the two distinct exact circles of radius R_c at z=+-sqrt(r^2-(R_c-R)^2) are clipped by the finite height (a circle on a cap plane is the rim tangency, unresolved). Cap planes crossing the tube (|h_c|<r) cut the exact circle pair R+-sqrt(r^2-h_c^2): radii inside the cap disk are cap circle components, a radius equal to R_c within the band is the rim tangency. Resolved circles carry exact lifts: iso-v side lines or cap UV circles on the cylinder, iso-v parallels at the exact rational-arc v parameter on the torus. Tangent contacts are never guessed; coincident_trim is unused (a cylinder side never coincides with a curved torus patch). Never authorizes topology changes. */
export const intersectCylinderTorus = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<CylinderTorusIntersection> =>
  callGeometryRust('brep_intersect_cylinder_torus', { first, second, options })

export type ConeTorusIntersection =
  | {
      kind: 'circle'
      curve: NurbsCurve
      center: Vec3
      radius: number
      normal: Vec3
      coneUv: CylinderPatchCurveLift[]
      torusUv: TorusPatchCurveLift[]
      maxSampleResidual: number
    }
  | (TracedIntersectionLoop & { coneUv: unknown[]; torusUv: unknown[] })
/** Analytic cone/torus (frustum/torus) for the canonical solids in the coaxial configuration only (the cone axis certified coincident with the torus axis, either orientation — anti-axial pairs oriented by the axes' dot sign; rigid affine placements admitted; true-apex cones admitted, an equal-radius frustum is a cylinder and is refused; strict ring torus R-r>=1e-5 — the constructor refuses horn and spindle tori). Non-canonical operands and clearly tilted or off-axis pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); recognition-scale tilts and near-coaxial offsets report near_coincidence, never forced coaxial. In the meridian half-plane the cone side is the slanted line (rho,z)=(r_b+m t,z_b+s t) against the torus circle (rho-R)^2+z^2=r^2 — one exact quadratic in the cone axial parameter: a provable miss resolves empty, the tangent line (double root) stays tangency_or_multiple_root, and distinct roots revolve into exact circles (radius rho*, height z*) clipped by the finite height (a root on a ring plane is the rim contact, unresolved; the rho*≈0 apex/pole guard is structurally unreachable for a strict ring torus and kept honest). Ring planes crossing the tube (|h_c|<r) cut the exact circle pair R+-sqrt(r^2-h_c^2): radii inside the ring disk are cap circle components, a radius equal to the ring radius within the band is the rim tangency. Resolved circles carry exact lifts: iso-v side lines or cap UV circles on the cone, iso-v parallels at the exact rational-arc v parameter on the torus. Tangent contacts are never guessed; coincident_trim is unused (a cone side never coincides with a curved torus patch). Never authorizes topology changes. */
export const intersectConeTorus = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<ConeTorusIntersection> =>
  callGeometryRust('brep_intersect_cone_torus', { first, second, options })

export type TorusTorusIntersection = {
  kind: 'circle'
  curve: NurbsCurve
  center: Vec3
  radius: number
  normal: Vec3
  firstUv: TorusPatchCurveLift[]
  secondUv: TorusPatchCurveLift[]
  maxSampleResidual: number
}
/** Analytic torus/torus for the canonical strict ring-torus solids in the coaxial configuration only (axes certified parallel and coincident, either orientation; the center planes may differ by an axial offset h; rigid affine placements admitted; R-r>=1e-5 — the constructor refuses horn and spindle tori). Non-canonical operands and clearly tilted or off-axis pairs are explicit unsupported_surface regions — never a numerical fallback (the general pair is a quartic); recognition-scale tilts and near-coaxial offsets report near_coincidence, never forced coaxial. In the meridian half-plane the section is circle/circle: two distinct roots revolve into two exact circles (radius rho*, height z*) with iso-v parallel lifts at the exact rational-arc v parameter on both 4x4 tilings; the meridian tangencies (double roots, external d==r1+r2 or internal d==|r1-r2|) and the pole-collapse guard stay tangency_or_multiple_root — tangent contacts are never guessed circles; equal meridian circles report coincident_trim; provably separate or contained meridian circles resolve empty. Never authorizes topology changes. */
export const intersectTorusTorus = (
  first: NurbsBrep,
  second: NurbsBrep,
  options: IntersectionOptions = {},
): IntersectionReport<TorusTorusIntersection> =>
  callGeometryRust('brep_intersect_torus_torus', { first, second, options })

/** Algebraic conversion without fitting samples; UV lines may lift to curved 3D geometry.
 * Conversion does not certify plane membership or authorize topology changes. */
export const intersectionTraceToNurbsCurve = (trace: IntersectionSurfaceTrace): NurbsCurve =>
  callGeometryRust('brep_intersection_trace_curve', { trace })
/** Separate numerical pieces; their knot domains use the original trace fraction. No sewing implied. */
export const intersectionTraceToNurbsCurveSegments = (trace: IntersectionSurfaceTrace): NurbsCurve[] =>
  callGeometryRust('brep_intersection_trace_curve_segments', { trace })
