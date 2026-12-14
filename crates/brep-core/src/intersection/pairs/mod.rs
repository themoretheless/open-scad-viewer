//! Analytic pair recognition, qualified traces and retained network
//! assembly. The Boolean dispatcher and the query API share this code.
// `unwrap`/`expect` in production code are counted per crate (`clippyUnwrap` pins, plan L6)
// and may only go down; prefer typed errors.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
use nurbs_core::{Error, Result, curve::Curve};

#[inline]
pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new("BREP_INTERSECTION_INVALID_INPUT", message)
}
use nurbs_intersect::vec3::norm;
use nurbs_intersect::*;
use std::f64::consts::{FRAC_PI_2 as QUARTER, TAU};

fn scaled_norm(vector: [f64; 3]) -> f64 {
    let scale = vector.iter().map(|v| v.abs()).fold(0., f64::max);
    if scale == 0. {
        return 0.;
    }
    norm(vector.map(|x| x / scale)) * scale
}

mod cone_cone;
mod cone_torus;
mod cylinder_cylinder;
mod cylinder_torus;
mod plane_bounds;
mod plane_equation;
mod plane_generators;
mod plane_support;
#[cfg(test)]
mod test_utils;
pub use plane_support::{PatchPointLift, SphereWallPoint};
pub(crate) use plane_support::{sphere_pair, wall_contact};
mod conic_lifts;
use plane_bounds::rect_halfplanes;
mod implicit_trace;
mod plane_cone;
mod plane_cylinder;
mod plane_sphere;
mod plane_torus;
pub(crate) mod retained;
mod sphere_cone;
mod sphere_cylinder;
mod sphere_torus;
pub(crate) use sphere_torus::completeness::radial::{radial_clearance, separated_radially};
pub(crate) use sphere_torus::completeness::separation::{ring_clearance, separate_ring_pair};
mod torus_torus;
mod trace_budget;
pub use crate::intersections::sphere_sphere::SupportRelation;
pub use crate::intersections::{SpherePatchCircle, SphereSphereComponent, intersect_sphere_sphere};
pub use cone_cone::{ConeConeComponent, intersect_cone_cone};
pub use cone_torus::{ConeTorusComponent, intersect_cone_torus};
pub use cylinder_cylinder::{CylinderCylinderComponent, intersect_cylinder_cylinder};
pub use cylinder_torus::{CylinderTorusComponent, intersect_cylinder_torus};
pub use plane_cone::{PlaneConeComponent, intersect_plane_cone};
pub use plane_cylinder::{PlaneCylinderComponent, intersect_plane_cylinder};
pub use plane_sphere::{PlanePatchCurve, PlaneSphereComponent, intersect_plane_sphere};
pub use plane_torus::{PlaneTorusComponent, TorusPatchCurve, intersect_plane_torus};
pub use sphere_cone::{SphereConeComponent, intersect_sphere_cone};
pub use sphere_cylinder::{CylinderPatchCurve, SphereCylinderComponent, intersect_sphere_cylinder};
pub use sphere_torus::{
    LIFT_TOLERANCE, SphereTorusComponent, TRACE_TOLERANCE, WallSection, cone_torus_boolean,
    cylinder_drill_boolean, cylinder_torus_boolean, intersect_revolution_walls,
    intersect_sphere_torus, sphere_cone_boolean, sphere_cylinder_boolean, sphere_torus_boolean,
    torus_torus_boolean,
};
pub use torus_torus::{TorusTorusComponent, intersect_torus_torus};

mod sphere_sphere {
    pub use crate::intersections::sphere_sphere::*;
}

use crate::intersections::{CanonicalPlane, recognize_plane};

#[cfg(test)]
mod pole_chart_qualification;
#[cfg(test)]
mod redundant_contracts;
