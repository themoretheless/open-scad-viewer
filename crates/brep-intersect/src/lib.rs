//! Analytic pair intersections on retained B-rep models: plane, sphere,
//! cylinder, cone and torus against each other, each recognised exactly on
//! the model and reported through the `nurbs-intersect` report schema. The
//! sphere–sphere pair still lives in `brep-core` beside the analytic
//! Booleans that consume it directly and is re-exported here.
// `unwrap`/`expect` in production code are counted per crate (`clippyUnwrap` pins, plan L6)
// and may only go down; prefer typed errors.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
use nurbs_core::{Error, Result, curve::Curve};

#[inline]
pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new("BREP_INTERSECTION_INVALID_INPUT", message)
}
use nurbs_intersect::*;
use nurbs_intersect::vec3::norm;
use std::f64::consts::{FRAC_PI_2 as QUARTER, TAU};

fn scaled_norm(vector: [f64; 3]) -> f64 {
    let scale = vector.iter().map(|v| v.abs()).fold(0., f64::max);
    if scale == 0. {
        return 0.;
    }
    let scaled = vector.map(|x| x / scale);
    scaled[0].hypot(scaled[1]).hypot(scaled[2]) * scale
}

#[cfg(test)]
mod test_utils;
mod cone_cone;
mod cone_torus;
mod cylinder_cylinder;
mod cylinder_torus;
mod plane_bounds;
use plane_bounds::rect_halfplanes;
mod plane_cone;
mod plane_cylinder;
mod plane_sphere;
mod plane_torus;
mod sphere_cone;
mod sphere_cylinder;
mod sphere_torus;
mod implicit_trace;
mod torus_torus;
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
    LIFT_TOLERANCE, SphereTorusComponent, TRACE_TOLERANCE, cone_torus_boolean,
    cylinder_drill_boolean, cylinder_torus_boolean, intersect_sphere_torus, sphere_cone_boolean,
    sphere_cylinder_boolean, sphere_torus_boolean, torus_torus_boolean,
};
pub use torus_torus::{TorusTorusComponent, intersect_torus_torus};
pub use brep_core::intersections::{SpherePatchCircle, SphereSphereComponent, intersect_sphere_sphere};

mod sphere_sphere { pub use brep_core::intersections::sphere_sphere::*; }

use brep_core::intersections::{CanonicalPlane, recognize_plane};

#[cfg(test)]
mod pole_chart_qualification;
