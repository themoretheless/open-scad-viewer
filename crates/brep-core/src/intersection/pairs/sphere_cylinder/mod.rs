//! Sphere/cylinder intersections on finite, recognized bodies.
//! Coaxial transverse sections give rational circles. Off-axis
//! crossings use certified wall and cap traces. A tangent point
//! requires exact support on the retained charts of both operands.
//! Unproved contacts, including ambiguous rims, stay unresolved.
mod off_axis;
#[cfg(feature = "codec")]
mod serialization;
use super::sphere_sphere::{
    self, CanonicalSphere, RECOGNITION, SpherePatchCircle, circle_arcs, circle_curve, lift,
};
use super::*;
use crate::Model;
pub(crate) use crate::intersections::{CanonicalCylinder, recognize_cylinder};

pub(crate) mod capped;
mod cylinder_patch_curve;
#[cfg(test)]
mod tests;
pub use cylinder_patch_curve::*;
