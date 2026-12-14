//! Analytic plane/sphere intersection for a canonical planar patch operand
//! and a canonical stereographic or pole-chart sphere solid.
//!
//! The plane operand is a standalone finite rectangular planar patch: a
//! one-face body-less model (a single open shell — bodies require closed
//! shells) whose single face is an exact bilinear affine surface over the
//! unit square with unit weights, exact unit-square boundary trims and four
//! corner vertices — the same surface construction a `cuboid` face uses,
//! admitted here as a rigidly placeable free patch. A
//! face embedded in a closed solid is not accepted: the operand must be the
//! patch alone. The sphere is recognized by `sphere_sphere::recognize_any`.
//! A clear miss resolves empty. Inside the recognition band, a tangent
//! point requires a double zero of the signed height on the retained
//! charts, a common exact position and a successful trim test. Ambiguity
//! remains `TangencyOrMultipleRoot`. Clear crossings give a circle of radius
//! sqrt(r^2 - d^2). The circle is clipped by the patch's finite rectangular
//! domain with exact trim parameters (circle/rectangle clipping in the
//! patch's UV coordinates, where the circle is an axis-aligned ellipse
//! because the patch is rectangular); a circle fully inside the domain
//! yields the full circle, boundary crossings yield clipped arcs, and a
//! tangency to a domain edge stays unresolved. Lifts: per-patch UV
//! circles/lines on the sphere via `sphere_sphere::lift` (full circle) or
//! `sphere_sphere::lift_clipped` (clipped arcs, with exact endpoint
//! inversion), and exact rational quadratic ellipse arcs in the plane UV.
//! Nothing here authorizes a topology change.
#[cfg(feature = "codec")]
mod serialization;
use super::sphere_sphere::{self, CanonicalSphere, SpherePatchCircle};
use super::*;
use crate::Model;

#[cfg(test)]
mod fixture;
#[cfg(test)]
pub(crate) use fixture::plane_patch;
mod plane_patch_curve;
#[cfg(test)]
mod tests;
pub use plane_patch_curve::*;
