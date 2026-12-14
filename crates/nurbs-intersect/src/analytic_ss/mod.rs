//! Exact contact classification and finite-domain analytic sections.
//! Rational sign tests act on the original, unnormalized inputs. Components
//! store rounded coordinates and independent local parameters. The result
//! alone never grants permission to modify topology.
#[cfg(feature = "codec")]
mod codec;
use crate::{
    Contact, Coverage, CurvePlaneComponent, CurvePoint, Options, Plane, Report, UnresolvedReason,
};
use nurbs_core::{Error, Result};

use crate::vec3::{add, cross, norm, scale as mul, sub};

mod analytic_ss_component;
mod cone_pair;
mod cylinder_pair;
mod cylinder_sphere;
mod exact_contact;
pub use exact_contact::{plane_plane, plane_sphere, sphere_sphere};
mod radical;
pub use cone_pair::cone_cone;
mod crossed;
pub use crossed::CrossedCylinderArc;
pub(crate) mod partition;
pub use cylinder_pair::cylinder_cylinder;
mod linear_profile;
pub use linear_profile::{plane_cone, plane_cylinder};
mod cylindrical;
mod path;
mod toroidal;
pub use cylindrical::cylinder_sphere;
pub use path::AxialArc;
pub use toroidal::{TorusArc, plane_torus};
#[cfg(test)]
mod tests;
pub use analytic_ss_component::*;
pub use cylinder_sphere::*;

mod revolution;
#[cfg(test)]
use crate::vec3::dot;
pub use revolution::{
    RevolutionArc, RingTorus, cone_cylinder, cone_sphere, cone_torus, cylinder_torus,
    oriented_tori, sphere_torus,
};

mod generators;
pub use generators::GeneratorArc;
