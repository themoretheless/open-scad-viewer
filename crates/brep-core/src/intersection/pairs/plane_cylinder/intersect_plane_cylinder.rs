use super::*;

/// Analytic plane/cylinder intersection of a canonical planar patch and a
/// canonical cylinder solid. Non-canonical operands are explicit
/// `UnsupportedSurface` regions. A double generator requires an exact
/// factor on the stored patches. Ambiguous clips remain unresolved.
pub fn intersect_plane_cylinder(
    plane_model: &Model,
    cylinder_model: &Model,
    options: Options,
) -> Result<Report<PlaneCylinderComponent>> {
    let options = options.validate()?;
    let mut report = Report::default();
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let (Some(plane), Some(cylinder)) = (
        recognize_plane(plane_model)?,
        recognize_cylinder(cylinder_model)?,
    ) else {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    };
    report.boxes_visited = 1;
    let g = dot(cylinder.axis, plane.normal);
    let terms = cylinder.radius
        + cylinder.half_height
        + plane.u_len
        + plane.v_len
        + sub(cylinder.center, plane.origin)
            .iter()
            .map(|v| v.abs())
            .fold(0., f64::max)
        + 1.;
    // Outward binary64 classification band: both recognition deviations plus
    // a rounding allowance on the section arithmetic and the dimensions.
    let band = plane.error + cylinder.error + 16. * f64::EPSILON * terms;
    // Angular certification: pure-rounding tilts snap, recognition-scale
    // tilts report near_coincidence, clearly oblique angles are exact.
    let angular_snap = 64. * f64::EPSILON
        + plane.error / plane.u_len.min(plane.v_len)
        + cylinder.error / (2. * cylinder.half_height);
    let ga = g.abs();
    // The dot product rounds to unit magnitude even at resolvable tilts.
    // Test the sine directly before taking the circular branch.
    let tilt = norm(cross(plane.normal, cylinder.axis));
    if tilt <= angular_snap {
        return circle_section(&plane, &cylinder, g, band, report);
    }
    if ga <= angular_snap {
        return ruling_section(
            plane_model,
            cylinder_model,
            &plane,
            &cylinder,
            band,
            options,
            report,
        );
    }
    if ga >= 1. - RECOGNITION || ga <= RECOGNITION {
        // Recognition-scale tilt: parallelism/perpendicularity cannot be
        // certified against the recognition deviations — never forced.
        report.unresolved(domain, UnresolvedReason::NearCoincidence);
        return Ok(report);
    }
    ellipse_section(cylinder_model, &plane, &cylinder, g, band, options, report)
}

/// Circle of a plane perpendicular to the cylinder axis.
fn circle_section(
    plane: &CanonicalPlane,
    cylinder: &CanonicalCylinder,
    g: f64,
    band: f64,
    mut report: Report<PlaneCylinderComponent>,
) -> Result<Report<PlaneCylinderComponent>> {
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let rect = rect_halfplanes(plane, band);
    // Plane perpendicular to the axis: exact circle at the section
    // height, clipped by the patch domain.
    let axial = dot(sub(plane.origin, cylinder.center), plane.normal) / g;
    let half = cylinder.half_height;
    if axial.abs() > half + band {
        return Ok(report);
    }
    if (axial.abs() - half).abs() <= band {
        // The plane coincides with a cap plane within the band: the
        // coincident cap/rim region is never a guessed circle.
        report.unresolved(domain, UnresolvedReason::CoincidentTrim);
        return Ok(report);
    }
    let center = std::array::from_fn(|k| cylinder.center[k] + axial * cylinder.axis[k]);
    let r = cylinder.radius;
    let e1 = plane.u.map(|x| x / plane.u_len);
    let e2 = plane.v.map(|x| x / plane.v_len);
    let [uc, vc] = plane_uv(plane, center);
    let w1 = [r / plane.u_len, 0.];
    let w2 = [0., r / plane.v_len];
    let (clip, tangent) = clip_ellipse([uc, vc], w1, w2, &rect);
    if tangent {
        report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
    }
    let v0 = (axial + half) / (2. * half);
    let point_at = |phi: f64| {
        std::array::from_fn::<f64, 3, _>(|k| {
            center[k] + r * (phi.cos() * e1[k] + phi.sin() * e2[k])
        })
    };
    let we1 = e1.map(|x| x * r);
    let we2 = e2.map(|x| x * r);
    match clip {
        EllipseClip::Empty => {}
        EllipseClip::Full if !tangent => {
            let curve = conic_sweep(center, we1, we2, 0., TAU);
            let max_sample_residual = side_plane_residuals(&curve, cylinder, plane, 16)?;
            report.components.push(PlaneCylinderComponent::Circle {
                curve,
                center,
                radius: r,
                normal: plane.normal,
                full: true,
                plane_uv: vec![PlanePatchCurve {
                    patch: 0,
                    arcs: conic_arcs_2d([uc, vc], w1, w2, 0., TAU),
                }],
                cylinder_uv: lift_circle_side_full(cylinder, v0),
                max_sample_residual,
            });
        }
        EllipseClip::Arcs(intervals) => {
            for (a, b) in intervals {
                let curve = conic_sweep(center, we1, we2, a, b);
                let max_sample_residual = side_plane_residuals(&curve, cylinder, plane, 9)?;
                report.components.push(PlaneCylinderComponent::Circle {
                    curve,
                    center,
                    radius: r,
                    normal: plane.normal,
                    full: false,
                    plane_uv: vec![PlanePatchCurve {
                        patch: 0,
                        arcs: conic_arcs_2d([uc, vc], w1, w2, a, b),
                    }],
                    cylinder_uv: lift_circle_side(cylinder, center, v0, &[(a, b)], point_at),
                    max_sample_residual,
                });
            }
        }
        // Tangency within the band: the full circle is withheld; the
        // unresolved region above carries the contact.
        EllipseClip::Full => {}
    }
    Ok(report)
}

/// Two rulings of a plane parallel to the cylinder axis.
fn ruling_section(
    plane_model: &Model,
    cylinder_model: &Model,
    plane: &CanonicalPlane,
    cylinder: &CanonicalCylinder,
    band: f64,
    options: Options,
    mut report: Report<PlaneCylinderComponent>,
) -> Result<Report<PlaneCylinderComponent>> {
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    // Plane parallel to the axis: two exact rulings at chord distance.
    let s0 = dot(plane.normal, sub(cylinder.center, plane.origin));
    let d = s0.abs();
    let r = cylinder.radius;
    if d > r + band {
        return Ok(report);
    }
    if (d - r).abs() <= band {
        // Only an exact double zero on the original side may turn a
        // recognition-band event into a tangent line.
        if let Some(section) = plane_generators::section(
            plane_model,
            plane,
            cylinder_model,
            cylinder.sides,
            None,
            band,
            options,
        )? && section.tangent
            && !section.ambiguous
        {
            for line in section.lines {
                report.components.push(PlaneCylinderComponent::Line {
                    curve: line.curve,
                    start: line.start,
                    end: line.end,
                    direction: line.direction,
                    contact: line.contact,
                    plane_uv: line.plane_uv,
                    cylinder_uv: line.side_uv,
                    max_sample_residual: line.residual,
                });
            }
        } else {
            report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        }
        return Ok(report);
    }
    let h2 = r * r - d * d;
    if !h2.is_finite() || h2 <= 0. {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let h = h2.sqrt();
    let e = cross(cylinder.axis, plane.normal);
    let e_len = e[0].hypot(e[1]).hypot(e[2]);
    if !e_len.is_finite() || e_len <= 0. {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let e = e.map(|x| x / e_len);
    let half = cylinder.half_height;
    let band_uv = [band / plane.u_len, band / plane.v_len];
    let du = dot(cylinder.axis, plane.u) / (plane.u_len * plane.u_len);
    let dv = dot(cylinder.axis, plane.v) / (plane.v_len * plane.v_len);
    for sign in [-1., 1.] {
        let foot: [f64; 3] =
            std::array::from_fn(|k| cylinder.center[k] - s0 * plane.normal[k] + sign * h * e[k]);
        let foot_uv = plane_uv(plane, foot);
        match clip_line_rect(foot_uv, [du, dv], -half, half, band, band_uv) {
            LineClip::Miss => {}
            LineClip::Tangent => {
                report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
            }
            LineClip::Span(lo, hi) => {
                let start: [f64; 3] = std::array::from_fn(|k| foot[k] + lo * cylinder.axis[k]);
                let end: [f64; 3] = std::array::from_fn(|k| foot[k] + hi * cylinder.axis[k]);
                let curve = Curve {
                    degree: 1,
                    knots: vec![0., 0., 1., 1.],
                    control_points: vec![start.to_vec(), end.to_vec()],
                    weights: vec![1., 1.],
                    periodic: false,
                };
                let cylinder_uv = lift_line(cylinder, foot, cylinder.axis, lo, hi);
                let plane_uv = vec![PlanePatchCurve {
                    patch: 0,
                    arcs: vec![Curve {
                        degree: 1,
                        knots: vec![0., 0., 1., 1.],
                        control_points: vec![
                            [foot_uv[0] + lo * du, foot_uv[1] + lo * dv].to_vec(),
                            [foot_uv[0] + hi * du, foot_uv[1] + hi * dv].to_vec(),
                        ],
                        weights: vec![1., 1.],
                        periodic: false,
                    }],
                }];
                let max_sample_residual = side_plane_residuals(&curve, cylinder, plane, 9)?;
                report.components.push(PlaneCylinderComponent::Line {
                    curve,
                    start,
                    end,
                    direction: cylinder.axis,
                    contact: Contact::Boundary,
                    plane_uv,
                    cylinder_uv,
                    max_sample_residual,
                });
            }
        }
    }
    Ok(report)
}

/// Clipped ellipse of a clearly oblique plane.
fn ellipse_section(
    cylinder_model: &Model,
    plane: &CanonicalPlane,
    cylinder: &CanonicalCylinder,
    g: f64,
    band: f64,
    options: Options,
    mut report: Report<PlaneCylinderComponent>,
) -> Result<Report<PlaneCylinderComponent>> {
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    let rect = rect_halfplanes(plane, band);
    // Clearly oblique: the exact ellipse with semi-minor R and semi-major
    // R / |axis.n|, clipped by the finite height and the patch domain in one
    // exact eccentric-angle clip (every constraint is linear in plane UV).
    let m = sub(cylinder.axis, plane.normal.map(|x| x * g));
    let s = m[0].hypot(m[1]).hypot(m[2]);
    if !s.is_finite() || s <= 0. {
        report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
        return Ok(report);
    }
    let major = m.map(|x| x / s);
    let minor = cross(plane.normal, major);
    let semi_major = cylinder.radius / g.abs();
    let semi_minor = cylinder.radius;
    let t = dot(sub(plane.origin, cylinder.center), plane.normal) / g;
    let center = std::array::from_fn(|k| cylinder.center[k] + t * cylinder.axis[k]);
    let uh = plane.u.map(|x| x / plane.u_len);
    let vh = plane.v.map(|x| x / plane.v_len);
    let w1 = [
        semi_major * dot(major, uh) / plane.u_len,
        semi_major * dot(major, vh) / plane.v_len,
    ];
    let w2 = [
        semi_minor * dot(minor, uh) / plane.u_len,
        semi_minor * dot(minor, vh) / plane.v_len,
    ];
    let c2 = plane_uv(plane, center);
    // The finite height as two half-planes in patch UV: the axial coordinate
    // of origin + u*U + v*V is a0 + u*au + v*av (model units).
    let a0 = dot(sub(plane.origin, cylinder.center), cylinder.axis);
    let au = dot(plane.u, cylinder.axis);
    let av = dot(plane.v, cylinder.axis);
    let half = cylinder.half_height;
    let mut halfplanes = rect.to_vec();
    halfplanes.push(Halfplane2 {
        normal: [au, av],
        offset: half - a0,
        band,
    });
    halfplanes.push(Halfplane2 {
        normal: [-au, -av],
        offset: half + a0,
        band,
    });
    let (clip, tangent) = clip_ellipse(c2, w1, w2, &halfplanes);
    if tangent {
        report.unresolved(domain.clone(), UnresolvedReason::TangencyOrMultipleRoot);
    }
    let we1 = major.map(|x| x * semi_major);
    let we2 = minor.map(|x| x * semi_minor);
    let mut wall = conic_lifts::Wall::cylinder(cylinder_model, cylinder, options);
    let mut push_ellipse = |report: &mut Report<PlaneCylinderComponent>,
                            start: f64,
                            end: f64,
                            full: bool|
     -> Result<()> {
        let curve = conic_sweep(center, we1, we2, start, end);
        let max_sample_residual = side_plane_residuals(&curve, cylinder, plane, 9)?;
        let cylinder_uv = wall.lift(&curve, &mut report.boxes_visited);
        report.components.push(PlaneCylinderComponent::Ellipse {
            curve,
            center,
            semi_major,
            semi_minor,
            major,
            minor,
            normal: plane.normal,
            full,
            plane_uv: vec![PlanePatchCurve {
                patch: 0,
                arcs: conic_arcs_2d(c2, w1, w2, start, end),
            }],
            cylinder_uv,
            max_sample_residual,
        });
        Ok(())
    };
    match clip {
        EllipseClip::Empty => {}
        EllipseClip::Full if !tangent => push_ellipse(&mut report, 0., TAU, true)?,
        EllipseClip::Arcs(intervals) => {
            for (a, b) in intervals {
                push_ellipse(&mut report, a, b, false)?;
            }
        }
        // Tangency within the band: the full ellipse is withheld; the
        // unresolved region above carries the contact.
        EllipseClip::Full => {}
    }
    Ok(report)
}
