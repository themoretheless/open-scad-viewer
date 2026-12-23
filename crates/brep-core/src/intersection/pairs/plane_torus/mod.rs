//! Analytic plane/torus intersection for a canonical planar patch operand
//! and a ring-torus solid for axial sections and isolated support points.
//!
//! The plane operand is the canonical finite rectangular planar patch of
//! `plane_sphere::recognize_plane` (one-face open model, exact bilinear
//! affine surface over the unit square, plane operand first). The torus
//! operand must be the exact canonical ring torus of `analytic::torus`:
//! sixteen rational biquadratic patches tiling four profile quadrants times
//! four revolution quadrants, with exact tensor-product weights, exact
//! unit-square boundary trims and sixteen ring/quadrant vertices, optionally
//! carried through a rigid affine placement (`recognize_torus` below). The
//! canonical constructor admits only strict ring tori (R - r >= 1e-5): horn
//! (r == R) and spindle (r > R) tori are refused at construction, so the
//! recognizer never certifies one and this cell never sees a
//! self-intersecting torus. Anything else is an explicit
//! `UnsupportedSurface` region — this cell never falls back to numerical
//! surface/surface subdivision.
//!
//! Axial plane placements give exact circles:
//! Plane perpendicular to the torus axis at axial height h from the center
//!   plane: |h| > r (clear beyond the outward band) resolves empty; |h| == r
//!   requires a double edge on the retained patches of both incident
//!   quadrant rows. With a proof this gives one tangent parallel,
//!   otherwise `TangencyOrMultipleRoot`. For |h| < r the two circles are
//!   radii R +- sqrt(r^2 - h^2) centered on the axis in the plane (h == 0 is
//!   the equator pair R +- r of the same branch). The circles are clipped by
//!   the patch's finite rectangular domain with exact eccentric-angle trims
//!   (`plane_sphere::clip_ellipse`); a tangency to a domain edge stays
//!   unresolved. An inner radius R - sqrt(r^2 - h^2) collapsing into the
//!   band would be an inner-tangency/horn configuration and stays
//!   unresolved (unreachable for a canonical strict ring torus, where
//!   R - r >= 1e-5; kept as an honest guard, never guessed through).
//! Plane containing the axis (normal perpendicular to the axis, center in
//!   the plane at pure-rounding scale): the two exact meridian circles of
//!   radius r centered at +-R along the in-plane line where the plane meets
//!   the center plane, clipped the same way. An offset inside the
//!   recognition-scale band reports `NearCoincidence` — never snapped.
//! A plane at the outer support can give a single double point in several
//! charts. Incidence and finite domain membership are checked exactly.
//! Clearly oblique planes and clearly offset planes parallel to the axis
//!   (Cassini ovals) cut quartic loops: traced, certified within
//!   `TRACE_TOLERANCE`, and complete by the critical levels of the height
//!   over the torus (`oblique`). Singular levels stay
//!   `TangencyOrMultipleRoot`; loops are cut at the edges of the finite
//!   rectangle (`clip`), and one touching an edge or passing through a corner
//!   stays `BoundaryCrossing`. Tilts inside the
//!   recognition-scale band off either axial configuration report
//!   `NearCoincidence`.
//! The plane through the center with `R sin(tilt) == r` at pure rounding
//!   scale cuts the two Villarceau circles, exact and clipped like the axial
//!   ones, with their crossings in `singular_points` (`villarceau`).
//! A plane can never coincide with a curved torus patch, so `CoincidentTrim`
//! is deliberately unused by this cell.
//!
//! Resolved axial curves are rational circles (full: four 90-degree arcs,
//! weights cos(pi/4), knots 0..=4; clipped: exact swept arcs) with UV lifts
//! on both operands: on the plane, exact rational quadratic ellipse arcs per
//! the `recognize_plane` metric; on the torus the perpendicular-plane
//! circles are iso-v parallels (constant exact v over the profile quadrant,
//! u clipped per revolution quadrant) and the through-axis circles are
//! iso-u meridians (constant exact u over the revolution quadrant, v
//! clipped per profile quadrant) — both are degree-1 UV line segments on
//! the exact patch grid for transverse sections. Double parallels use
//! rational pcurves on both incident rows, checked on the full curve
//! parameter interval. Classification uses outward
//! binary64 bands widened by both recognition deviations; the angular snap
//! is 64 binary64 epsilons plus the recognition-error angular allowances,
//! and recognition-scale tilts report `NearCoincidence`, never forced.
//! Nothing here authorizes a topology change.
#[cfg(feature = "codec")]
mod serialization;
use super::plane_sphere::{
    EllipseClip, PlanePatchCurve, clip_ellipse, conic_arcs_2d, conic_sweep,
};
use crate::intersections::sphere_sphere::{RECOGNITION, ccw_intersect, circle_curve};
pub(crate) use crate::intersections::{CanonicalTorus, recognize_torus};
use super::*;
use crate::Model;


type TorusLift<'a> = dyn Fn(&CanonicalTorus, &[(f64, f64)]) -> Vec<TorusPatchCurve> + 'a;

mod clip;
mod oblique;
mod section;
pub use section::intersect_plane_torus;
mod tangent;
mod torus_patch_curve;
mod villarceau;
#[cfg(test)]
mod tests;
pub use torus_patch_curve::*;
