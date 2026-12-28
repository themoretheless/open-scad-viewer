//! A solid with flat faces beside a torus, decided without any intersection.
use crate::features::direct_edit::{dot, sub};
use crate::{Model, Result};

/// Prove that a planar-faced polyhedron clears a canonical torus. Its control
/// hull is bounded by an AABB in the torus frame; the meridian distance from
/// that box to the ring centre is a conservative lower bound for every point.
pub(super) fn polyhedron_clears_torus(polyhedron: &Model, torus_model: &Model) -> Result<bool> {
    if polyhedron.edges.iter().any(|edge| edge.curve.degree != 1)
        || polyhedron
            .faces
            .iter()
            .any(|face| face.surface.degree_u != 1 || face.surface.degree_v != 1)
    {
        return Ok(false);
    }
    let Some(torus) = crate::intersections::recognize_torus(torus_model)? else {
        return Ok(false);
    };
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in polyhedron
        .faces
        .iter()
        .flat_map(|face| face.surface.control_points.iter().flatten())
    {
        let d = sub([p[0], p[1], p[2]], torus.center);
        let local = [
            dot(d, torus.frame[0]),
            dot(d, torus.frame[1]),
            dot(d, torus.axis),
        ];
        for k in 0..3 {
            lo[k] = lo[k].min(local[k]);
            hi[k] = hi[k].max(local[k]);
        }
    }
    let distance_to_zero = |axis: usize| {
        if lo[axis] <= 0. && hi[axis] >= 0. {
            0.
        } else {
            lo[axis].abs().min(hi[axis].abs())
        }
    };
    let rho_min = distance_to_zero(0).hypot(distance_to_zero(1));
    let rho_max = lo[0]
        .abs()
        .max(hi[0].abs())
        .hypot(lo[1].abs().max(hi[1].abs()));
    let radial = if rho_min <= torus.major && rho_max >= torus.major {
        0.
    } else {
        (rho_min - torus.major)
            .abs()
            .min((rho_max - torus.major).abs())
    };
    let clearance = radial.hypot(distance_to_zero(2));
    let scale = lo
        .iter()
        .chain(hi.iter())
        .fold(1f64, |scale, v| scale.max(v.abs()))
        + torus.major
        + torus.minor;
    let band = polyhedron.tolerance_mm + torus.error + 64. * f64::EPSILON * scale;
    Ok(clearance > torus.minor + band)
}
