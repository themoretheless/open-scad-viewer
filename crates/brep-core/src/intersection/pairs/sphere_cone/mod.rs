//! Sphere/cone intersections on finite, recognized bodies.
//! Coaxial transverse sections give rational circles. Off-axis
//! crossings use certified wall and cap traces. A tangent point
//! requires exact support on the retained charts of both operands.
//! Unproved contacts, including ambiguous rims, stay unresolved.
mod off_axis;
#[cfg(feature = "codec")]
mod serialization;
use super::plane_cone::{CanonicalCone, recognize_cone};
use super::sphere_cylinder::CylinderPatchCurve;
use super::*;
use crate::Model;
#[cfg(test)]
use crate::intersections::sphere_sphere::ARC_WEIGHT;
use crate::intersections::sphere_sphere::{
    self, CanonicalSphere, RECOGNITION, SpherePatchCircle, circle_arcs, circle_curve, lift,
};

mod sphere_cone_component;
#[cfg(test)]
mod tests;
pub use sphere_cone_component::*;
