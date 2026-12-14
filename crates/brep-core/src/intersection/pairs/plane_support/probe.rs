//! Shared broad phase for intersections and regularized Booleans.
//! Floating bands select candidates only. The narrow phase uses the
//! retained surfaces and the exact binary values of their controls.
use super::super::{dot, scaled_norm, sub};
use super::{Model, Options, SphereWallPoint, support_point};
use crate::intersections::{
    CanonicalCone, CanonicalCylinder, recognize_cone, recognize_cylinder,
    sphere_sphere::{CanonicalSphere, recognize_any},
};
use nurbs_core::Result;

pub(crate) struct WallProbe {
    pub axial: f64,
    pub radial: f64,
    pub band: f64,
    pub terms: f64,
    pub at_side: bool,
    pub at_cap: bool,
    interior: bool,
}

impl WallProbe {
    pub(crate) fn cylinder(sphere: &CanonicalSphere, cylinder: &CanonicalCylinder) -> Self {
        let offset = sub(sphere.center, cylinder.center);
        let axial = dot(offset, cylinder.axis);
        let radial = scaled_norm(sub(offset, cylinder.axis.map(|x| x * axial)));
        let terms = axial.abs() + cylinder.half_height + sphere.radius + cylinder.radius + 1.;
        let band = sphere.error + cylinder.error + 16. * f64::EPSILON * terms;
        let caps = [-cylinder.half_height, cylinder.half_height];
        let wall = radial - cylinder.radius;
        Self::new(sphere, axial, radial, terms, band, wall, caps)
    }

    pub(crate) fn cone(sphere: &CanonicalSphere, cone: &CanonicalCone) -> Self {
        let offset = sub(sphere.center, cone.bottom);
        let axial = dot(offset, cone.axis);
        let radial = scaled_norm(sub(offset, cone.axis.map(|x| x * axial)));
        let terms = axial.abs() + cone.height + sphere.radius + cone.r_bottom + cone.r_top + 1.;
        let band = sphere.error + cone.error + 16. * f64::EPSILON * terms;
        let wall = (radial - cone.r_bottom - cone.slope * axial) / cone.slope.hypot(1.);
        Self::new(sphere, axial, radial, terms, band, wall, [0., cone.height])
    }

    fn new(
        sphere: &CanonicalSphere,
        axial: f64,
        radial: f64,
        terms: f64,
        band: f64,
        wall: f64,
        caps: [f64; 2],
    ) -> Self {
        Self {
            axial,
            radial,
            terms,
            band,
            at_cap: caps
                .iter()
                .any(|t| ((axial - *t).abs() - sphere.radius).abs() <= band),
            at_side: radial > band && (wall.abs() - sphere.radius).abs() <= band,
            interior: axial > caps[0] + band && axial < caps[1] - band && wall < -band,
        }
    }

    pub(crate) fn verify(
        &self,
        sphere: &Model,
        solid: &Model,
        options: Options,
        visited: &mut usize,
    ) -> Option<SphereWallPoint> {
        if !self.at_cap && !self.at_side {
            return None;
        }
        let hit = support_point(sphere, solid, options, visited)?;
        // A completely separated boundary is contained only on the
        // material side of the finite solid. Require the sphere center
        // strictly inside the wall and between both cap planes.
        (!hit.internal || self.interior).then_some(hit)
    }
}

pub(crate) fn wall_contact(
    sphere: &Model,
    solid: &Model,
    is_cylinder: bool,
) -> Result<Option<SphereWallPoint>> {
    let Some(frame) = recognize_any(sphere)? else {
        return Ok(None);
    };
    let probe = if is_cylinder {
        recognize_cylinder(solid)?.map(|c| WallProbe::cylinder(&frame, &c))
    } else {
        recognize_cone(solid)?.map(|c| WallProbe::cone(&frame, &c))
    };
    Ok(probe.and_then(|p| p.verify(sphere, solid, Options::default(), &mut 1)))
}
