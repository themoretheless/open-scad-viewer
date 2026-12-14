//! Affine charts retain their original degrees, knot vectors and UV domains.
//! A planar image on its own does not imply an affine inverse parameterization.
use super::*;
use nurbs_core::surface_injectivity::certify_affine_parameterization;

pub(crate) fn affine_frame(surface: &Surface) -> Option<AffineFrame> {
    let chart = certify_affine_parameterization(surface)?;
    let p = &chart.control_points;
    let origin = point3(&p[0][0]);
    let u = sub(point3(&p[1][0]), origin);
    let v = sub(point3(&p[0][1]), origin);
    let n = cross(u, v);
    let square = dot(n, n);
    if !square.is_finite() || square <= f64::MIN_POSITIVE {
        return None;
    }
    Some(AffineFrame {
        origin,
        u,
        v,
        domain: surface_domain(surface),
    })
}

impl AffineFrame {
    pub(super) fn project(self, point: [f64; 3]) -> Result<[f64; 2]> {
        let normal = cross(self.u, self.v);
        let denominator = dot(normal, normal);
        let delta = sub(point, self.origin);
        let uv = [
            dot(cross(delta, self.v), normal),
            dot(cross(self.u, delta), normal),
        ];
        let projected: [f64; 2] = std::array::from_fn(|i| {
            let lo = self.domain[2 * i];
            let hi = self.domain[2 * i + 1];
            lo + (uv[i] / denominator) * (hi - lo)
        });
        if projected.iter().any(|p| !p.is_finite()) {
            return Err(invalid("Non-finite inverse chart projection"));
        }
        Ok(projected)
    }

    fn lift(self, point: &[f64]) -> Vec<f64> {
        let [a, b, c, d] = self.domain;
        let u = (point[0] - a) / (b - a);
        let v = (point[1] - c) / (d - c);
        (0..3)
            .map(|i| self.origin[i] + self.u[i] * u + self.v[i] * v)
            .collect()
    }
}

/// A straight, uniformly parameterized iso line uses the carrier's own
/// restriction. Other supported UV curves live on affine targets, where
/// transforming each pole preserves both the weights and the original clock.
pub(super) fn lift_pcurve(surface: &Surface, plane: Option<Plane>, uv: &Curve) -> Result<Curve> {
    uv.validate()?;
    let domain = surface_domain(surface);
    if uv
        .control_points
        .iter()
        .any(|p| p.len() != 2 || (0..2).any(|i| p[i] < domain[2 * i] || p[i] > domain[2 * i + 1]))
    {
        // A pole may be outside even though the entire rational path is
        // inside. In this case require a complete original chart proof.
        return exact_single(surface, uv)?
            .ok_or_else(|| invalid("No single certified spatial curve for the pcurve domain"));
    }
    if let Some(frame) = affine_frame(surface) {
        let lifted = Curve {
            control_points: uv.control_points.iter().map(|p| frame.lift(p)).collect(),
            ..uv.clone()
        };
        lifted.validate()?;
        return Ok(lifted);
    }
    if uv.degree == 1
        && uv.control_points.len() == 2
        && uv.weights[0] == uv.weights[1]
        && !uv.periodic
        && uv.knots[0] == uv.knots[1]
        && uv.knots[2] == uv.knots[3]
    {
        let points = &uv.control_points;
        let start = [points[0][0], points[0][1]];
        let end = [points[1][0], points[1][1]];
        if (start[0] == end[0] || start[1] == end[1])
            && let Some(plane) = plane
        {
            return SurfaceTrace::Line {
                surface: surface.clone(),
                plane,
                start,
                end,
            }
            .to_curve();
        }
    }
    if let Some(curve) = exact_single(surface, uv)? {
        return Ok(curve);
    }
    // The continuous agreement verifier bounds the complete lifted path.
    // A fitted polyline or a set of endpoint matches is never sufficient.
    nurbs_core::curve_surface_agreement::lift(uv, surface, None, 1e-9, 100_000)?
        .curve
        .ok_or_else(|| invalid("No single spatial curve verified for this pcurve"))
}

fn exact_single(surface: &Surface, uv: &Curve) -> Result<Option<Curve>> {
    let Some(mut pieces) = nurbs_core::editing::exact_projective::lift_pcurve_to_surface(
        surface,
        uv,
        cad_predicates::MAX_WORK,
    )?
    .pieces
    else {
        return Ok(None);
    };
    Ok(if pieces.len() == 1 {
        pieces.pop()
    } else {
        None
    })
}
