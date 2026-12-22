use super::torus_patch_curve::{
    TorusCircleSection, circle_components, lift_meridian, lift_parallel, plane_uv_metric,
};
use super::*;

/// Intersect a finite plane with a canonical ring torus. Circles include
/// transverse parallels, meridians and proven double parallels. A supporting
/// point can be recognized in any direction. General quartic crossings
/// outside the axial cases remain explicit unsupported regions.
pub fn intersect_plane_torus(
    plane_model: &Model,
    torus_model: &Model,
    options: Options,
) -> Result<Report<PlaneTorusComponent>> {
    let options = options.validate()?;
    let mut report = Report::default();
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let (Some(plane), Some(torus)) = (recognize_plane(plane_model)?, recognize_torus(torus_model)?)
    else {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    };
    report.boxes_visited = 1;
    let scale = plane.u_len
        + plane.v_len
        + torus.major
        + torus.minor
        + sub(torus.center, plane.origin)
            .iter()
            .map(|v| v.abs())
            .fold(0., f64::max)
        + 1.;
    // Outward binary64 classification band: both recognition deviations plus
    // a rounding allowance on the distance arithmetic.
    let band = plane.error + torus.error + 16. * f64::EPSILON * scale;
    // Angular certification (the plane/cylinder discipline): pure-rounding
    // tilts snap, recognition-scale tilts report near_coincidence, clearly
    // oblique angles are refused as unsupported.
    let angular_snap = 64. * f64::EPSILON
        + plane.error / plane.u_len.min(plane.v_len)
        + torus.error / (2. * torus.major);
    let g = dot(plane.normal, torus.axis);
    let ga = g.abs();
    // The dot product rounds to unit magnitude even at resolvable tilts.
    // Test the sine directly before taking the circular branch.
    let tilt = norm(cross(plane.normal, torus.axis));
    let perpendicular = tilt <= angular_snap;
    let parallel = ga <= angular_snap;
    // Support distance of a ring torus in the plane normal direction.
    // An oblique support can be a point, even when a crossing section
    // would require a general quartic.
    let reach = torus.major * tilt + torus.minor;
    let distance = dot(plane.normal, sub(torus.center, plane.origin)).abs();
    if !perpendicular && (distance - reach).abs() <= band {
        match plane_support::isolated(
            plane_model,
            torus_model,
            torus.center,
            options,
            &mut report.boxes_visited,
        ) {
            Some(Some(hit)) => report.components.push(PlaneTorusComponent::Point {
                point: hit.point,
                plane_uv: hit.plane_uv,
                torus_uv: hit.sides,
                multiplicity: 2,
                max_sample_residual: hit.residual,
            }),
            Some(None) => {}
            None => report.unresolved(
                domain,
                if report.boxes_visited == options.max_boxes {
                    UnresolvedReason::BudgetExceeded
                } else {
                    UnresolvedReason::TangencyOrMultipleRoot
                },
            ),
        }
        return Ok(report);
    }
    if !perpendicular && !parallel {
        if ga >= 1. - RECOGNITION || ga <= RECOGNITION {
            // Recognition-scale tilt off an axial configuration: never forced.
            report.unresolved(domain, UnresolvedReason::NearCoincidence);
        } else {
            // The general oblique plane/torus section is a quartic with
            // Villarceau degeneracies — out of scope, honestly refused.
            report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        }
        return Ok(report);
    }
    if perpendicular {
        return perpendicular_section(
            plane_model,
            torus_model,
            &plane,
            &torus,
            band,
            options,
            report,
        );
    }
    meridian_section(&plane, &torus, band, angular_snap, scale, report)
}

/// Two parallel circles of a plane perpendicular to the torus axis.
fn perpendicular_section(
    plane_model: &Model,
    torus_model: &Model,
    plane: &CanonicalPlane,
    torus: &CanonicalTorus,
    band: f64,
    options: Options,
    mut report: Report<PlaneTorusComponent>,
) -> Result<Report<PlaneTorusComponent>> {
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let rect = rect_halfplanes(plane, band);
    // Plane (anti-)perpendicular to the axis: axial height of the plane
    // above the center plane (constant on the plane when n || axis).
    let h = dot(torus.axis, sub(plane.origin, torus.center));
    let ah = h.abs();
    let r = torus.minor;
    if ah > r + band {
        // Provable miss: the whole band clears the minor radius.
        return Ok(report);
    }
    if ah >= (r - band).max(0.) {
        if let Some(parts) = tangent::ring(
            plane_model,
            torus_model,
            plane,
            torus,
            h,
            &rect,
            options,
            &mut report.boxes_visited,
        )? {
            report.components = parts;
        } else {
            report.unresolved(
                domain,
                if report.boxes_visited == options.max_boxes {
                    UnresolvedReason::BudgetExceeded
                } else {
                    UnresolvedReason::TangencyOrMultipleRoot
                },
            );
        }
        return Ok(report);
    }
    let s2 = r * r - h * h;
    if !s2.is_finite() || s2 <= 0. {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let s = s2.sqrt();
    if torus.major - s <= band {
        // Inner-radius collapse (inner tangency / horn): unreachable for
        // a canonical strict ring torus, kept unresolved, never guessed.
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let circle_center = std::array::from_fn(|k| torus.center[k] + h * torus.axis[k]);
    for side in [1., -1.] {
        let rho = torus.major + side * s;
        // Profile angle: cos(phi) = side*s/r, sin(phi) = h/r.
        let profile = h.atan2(side * s).rem_euclid(TAU);
        let w1 = torus.frame[0].map(|x| x * rho);
        let w2 = torus.frame[1].map(|x| x * rho);
        let (uv_center, uv_w1, uv_w2) = plane_uv_metric(plane, circle_center, w1, w2);
        let (clip, tangent) = clip_ellipse(uv_center, uv_w1, uv_w2, &rect);
        if tangent {
            // The circle touches the patch boundary within the band:
            // unresolved alongside any resolved arc components; a full
            // circle is withheld, never guessed through the touch.
            report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
        }
        let clip = match (&clip, tangent) {
            (EllipseClip::Full, true) => EllipseClip::Empty,
            (clip, _) => clip.clone(),
        };
        let section = TorusCircleSection {
            center: circle_center,
            radius: rho,
            w1,
            w2,
            clip,
            uv_center,
            uv_w1,
            uv_w2,
        };
        report.components.extend(circle_components(
            torus,
            plane,
            section,
            &|t: &CanonicalTorus, arcs: &[(f64, f64)]| lift_parallel(t, profile, arcs),
        )?);
    }
    Ok(report)
}

/// Meridian circle pair of a plane through the torus axis.
fn meridian_section(
    plane: &CanonicalPlane,
    torus: &CanonicalTorus,
    band: f64,
    angular_snap: f64,
    scale: f64,
    mut report: Report<PlaneTorusComponent>,
) -> Result<Report<PlaneTorusComponent>> {
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let rect = rect_halfplanes(plane, band);
    // Parallel to the axis: the through-axis meridian pair is analytic only
    // when the plane contains the axis (center in the plane at pure rounding
    // scale). A certified offset plane cuts a Cassini oval: refused.
    let d = dot(plane.normal, sub(torus.center, plane.origin));
    let ad = d.abs();
    if ad > angular_snap * scale {
        if ad <= band + RECOGNITION * scale {
            report.unresolved(domain, UnresolvedReason::NearCoincidence);
        } else {
            report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        }
        return Ok(report);
    }
    let m = cross(torus.axis, plane.normal);
    let m_len = m[0].hypot(m[1]).hypot(m[2]);
    if !m_len.is_finite() || m_len <= 0. {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    }
    let m = m.map(|x| x / m_len);
    let r = torus.minor;
    for side in [1., -1.] {
        let inward = m.map(|x| x * side);
        let circle_center = std::array::from_fn(|k| torus.center[k] + side * torus.major * m[k]);
        // Circle basis (outward radial, axis): the circle parameter is the
        // profile angle exactly.
        let w1 = inward.map(|x| x * r);
        let w2 = torus.axis.map(|x| x * r);
        let revolution = dot(inward, torus.frame[1])
            .atan2(dot(inward, torus.frame[0]))
            .rem_euclid(TAU);
        let (uv_center, uv_w1, uv_w2) = plane_uv_metric(plane, circle_center, w1, w2);
        let (clip, tangent) = clip_ellipse(uv_center, uv_w1, uv_w2, &rect);
        if tangent {
            report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
        }
        let clip = match (&clip, tangent) {
            (EllipseClip::Full, true) => EllipseClip::Empty,
            (clip, _) => clip.clone(),
        };
        let section = TorusCircleSection {
            center: circle_center,
            radius: r,
            w1,
            w2,
            clip,
            uv_center,
            uv_w1,
            uv_w2,
        };
        report.components.extend(circle_components(
            torus,
            plane,
            section,
            &|t: &CanonicalTorus, arcs: &[(f64, f64)]| lift_meridian(t, revolution, arcs),
        )?);
    }
    Ok(report)
}
