use super::*;

/// The two operands of a sphere/cone intersection: their models and
/// canonical forms.
#[derive(Clone, Copy)]
pub(super) struct Pair<'a> {
    pub(super) sphere_model: &'a Model,
    pub(super) cone_model: &'a Model,
    pub(super) sphere: &'a CanonicalSphere,
    pub(super) cone: &'a CanonicalCone,
}

fn capped_cycles(
    mut report: Report<SphereConeComponent>,
    domain: Vec<f64>,
    pair: Pair<'_>,
    traced: Result<Vec<crate::intersection::pairs::implicit_trace::TracedLoop>>,
    other_nappe: Result<Vec<crate::intersection::pairs::implicit_trace::TracedLoop>>,
    s_implicit: &crate::intersection::pairs::implicit_trace::SphereImplicit,
    c_implicit: &crate::intersection::pairs::implicit_trace::ConeImplicit,
) -> Result<Report<SphereConeComponent>> {
    let Pair {
        sphere,
        cone,
        sphere_model,
        cone_model,
    } = pair;
    let frame = [cone.frame[0], cone.frame[1], cone.axis];
    let (loops, other_nappe) = match traced.and_then(|own| Ok((own, other_nappe?))) {
        Ok(loops) => loops,
        Err(e) => {
            let reason = if e.message.contains("tangency") {
                UnresolvedReason::TangencyOrMultipleRoot
            } else {
                UnresolvedReason::UnsupportedSurface
            };
            report.unresolved(domain, reason);
            return Ok(report);
        }
    };
    let wall: Vec<Vec<Curve>> = loops.iter().map(|l| l.pieces.clone()).collect();
    let all: Vec<Vec<Curve>> = wall
        .iter()
        .cloned()
        .chain(other_nappe.into_iter().map(|l| l.pieces))
        .collect();
    let quadric = crate::intersection::pairs::sphere_torus::completeness::Quadric::Cone {
        bottom: cone.bottom,
        frame,
        r_bottom: cone.r_bottom,
        slope: cone.slope,
    };
    let complete = crate::intersection::pairs::sphere_torus::completeness::certify_complete_against(
        sphere,
        &quadric,
        sphere_model,
        &all,
    );
    let slab = crate::intersection::pairs::sphere_cylinder::capped::Slab {
        origin: cone.bottom,
        frame,
        planes: [(0., cone.r_bottom), (cone.height, cone.r_top)],
    };
    let wall_distance = |p: [f64; 3]| {
        let d = sub(p, cone.bottom);
        let z = dot(d, cone.axis);
        let rho = dot(d, frame[0]).hypot(dot(d, frame[1]));
        (rho - cone.r_bottom - cone.slope * z).abs() / cone.slope.hypot(1.)
    };
    let Some(cycles) = crate::intersection::pairs::sphere_cylinder::capped::certified_cycles(
        crate::intersection::pairs::sphere_torus::traced_lift::SphereSides {
            sphere,
            other: crate::intersection::pairs::sphere_torus::traced_lift::Other::Cone(cone),
            sphere_model,
            other_model: cone_model,
        },
        &slab,
        s_implicit,
        c_implicit,
        &wall_distance,
        &wall,
    )?
    else {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    };
    if cycles.is_empty() && !complete {
        report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
        return Ok(report);
    }
    for cycle in cycles {
        report.components.push(SphereConeComponent::Traced {
            spans: cycle
                .pieces
                .iter()
                .map(|c| c.control_points.len() / 3)
                .sum(),
            pieces: cycle.pieces,
            distance_bound: cycle.distance_bound,
            complete,
            sphere_uv: cycle.sphere_uv,
            cone_uv: cycle
                .other_uv
                .into_iter()
                .map(|(patch, arcs)| CylinderPatchCurve { patch, arcs })
                .collect(),
            lift_deviation: cycle.lift_deviation,
        });
    }
    Ok(report)
}

/// Trace an off-axis intersection on the cone wall. When the sphere reaches a
/// cap plane, certify closed cycles against the finite cone and its caps.
pub(super) fn off_axis(
    mut report: Report<SphereConeComponent>,
    domain: Vec<f64>,
    pair: Pair<'_>,
    s0: f64,
    d_perp: f64,
    band: f64,
    terms: f64,
) -> Result<Report<SphereConeComponent>> {
    let Pair {
        sphere_model,
        cone_model,
        sphere,
        cone,
    } = pair;
    let r = sphere.radius;
    let reaches_cap = s0 - r <= band || s0 + r >= cone.height - band;
    let mut meets_other_nappe = false;
    let mut wall_radius = 0.;
    if reaches_cap {
        if s0 - r > cone.height + band || s0 + r < -band {
            return Ok(report);
        }
        if (s0 - r - cone.height).abs() <= band
            || (s0 + r).abs() <= band
            || (s0 - r).abs() <= band
            || (s0 + r - cone.height).abs() <= band
        {
            report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
            return Ok(report);
        }
        // The nappes of the double cone meet only at the apex. A sphere that
        // stays clear of that point therefore meets each nappe in separate
        // components, and a loop never changes nappe.
        let apex = -cone.r_bottom / cone.slope;
        let apex_gap = ((s0 - apex).hypot(d_perp) - r).abs();
        if apex_gap <= band {
            report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot);
            return Ok(report);
        }
        // No point of the sphere is closer to the apex than the gap, so this
        // bounds the wall radius along every loop from below.
        wall_radius = apex_gap * cone.slope.abs() / cone.slope.hypot(1.);
        meets_other_nappe = other_nappe_distance(s0 - apex, d_perp, cone.slope) <= r + band;
    }
    let radius_at = |z: f64| cone.r_bottom + cone.slope * z;
    let (c_lo, c_hi) = {
        let (a, b) = (radius_at(s0 - r), radius_at(s0 + r));
        (a.min(b), a.max(b))
    };
    // Points of the sphere are within [d_perp - r, d_perp + r] of the axis.
    let misses_wall = d_perp - r > c_hi + band || d_perp + r < c_lo - band;
    if misses_wall && !reaches_cap {
        return Ok(report);
    }
    let frame = [cone.frame[0], cone.frame[1], cone.axis];
    let s_implicit = crate::intersection::pairs::implicit_trace::SphereImplicit {
        center: sphere.center,
        radius: r,
    };
    let c_implicit = crate::intersection::pairs::implicit_trace::ConeImplicit {
        bottom: cone.bottom,
        frame,
        r_bottom: cone.r_bottom,
        slope: cone.slope,
    };
    let seed = |theta: f64, phi: f64| -> [f64; 3] {
        let (st, ct) = theta.sin_cos();
        let (sp, cp) = phi.sin_cos();
        std::array::from_fn(|k| {
            sphere.center[k]
                + r * (st * cp * frame[0][k] + st * sp * frame[1][k] + ct * frame[2][k])
        })
    };
    let profile = |p: [f64; 3]| radius_at(dot(sub(p, cone.bottom), cone.axis));
    let traced = if misses_wall {
        Ok(Vec::new())
    } else {
        crate::intersection::pairs::implicit_trace::trace_intersection_where(
            &s_implicit,
            &c_implicit,
            seed,
            &|p| !meets_other_nappe || profile(p) > 0.,
            terms + d_perp,
            // Step scale from the wall radius over the part of the sphere's
            // axial span inside the solid: past an apex plane the linear
            // profile goes negative and would collapse the step.
            r.min(
                radius_at((s0 - r).clamp(0., cone.height))
                    .min(radius_at((s0 + r).clamp(0., cone.height)))
                    .max(wall_radius)
                    .max(1e-3),
            ),
            crate::intersection::pairs::TRACE_TOLERANCE,
        )
    };
    if reaches_cap {
        // The same quadric with the profile negated is positive on the other
        // nappe. Its loops are not part of the solid, but the completeness
        // certificate counts every zero of the shared equation.
        let other = if meets_other_nappe {
            crate::intersection::pairs::implicit_trace::trace_intersection_where(
                &s_implicit,
                &crate::intersection::pairs::implicit_trace::ConeImplicit {
                    bottom: cone.bottom,
                    frame,
                    r_bottom: -cone.r_bottom,
                    slope: -cone.slope,
                },
                seed,
                &|p| profile(p) < 0.,
                terms + d_perp,
                r.min(wall_radius.max(1e-3)),
                crate::intersection::pairs::TRACE_TOLERANCE,
            )
        } else {
            Ok(Vec::new())
        };
        return capped_cycles(report, domain, pair, traced, other, &s_implicit, &c_implicit);
    }
    match traced {
        Ok(loops) if !loops.is_empty() => {
            let all: Vec<Vec<Curve>> = loops.iter().map(|l| l.pieces.clone()).collect();
            let complete =
                crate::intersection::pairs::sphere_torus::completeness::certify_complete_against(
                    sphere,
                    &crate::intersection::pairs::sphere_torus::completeness::Quadric::Cone {
                        bottom: cone.bottom,
                        frame,
                        r_bottom: cone.r_bottom,
                        slope: cone.slope,
                    },
                    sphere_model,
                    &all,
                );
            for l in loops {
                let Ok((sphere_uv, side_uv, lift_deviation)) =
                    crate::intersection::pairs::sphere_torus::traced_lift::lift_traced_with(
                        sphere,
                        crate::intersection::pairs::sphere_torus::traced_lift::Other::Cone(cone),
                        sphere_model,
                        cone_model,
                        &l.pieces,
                    )
                else {
                    report.components.clear();
                    report.unresolved(domain, UnresolvedReason::UnsupportedSurface);
                    return Ok(report);
                };
                report.components.push(SphereConeComponent::Traced {
                    pieces: l.pieces,
                    distance_bound: l.distance_bound,
                    spans: l.spans,
                    complete,
                    sphere_uv,
                    cone_uv: side_uv
                        .into_iter()
                        .map(|(patch, arcs)| CylinderPatchCurve { patch, arcs })
                        .collect(),
                    lift_deviation,
                });
            }
        }
        Ok(_) => report.unresolved(domain, UnresolvedReason::UnsupportedSurface),
        Err(e) if e.message.contains("tangency") => {
            report.unresolved(domain, UnresolvedReason::TangencyOrMultipleRoot)
        }
        Err(_) => report.unresolved(domain, UnresolvedReason::UnsupportedSurface),
    }
    Ok(report)
}

/// Distance from a point in the meridian half-plane (axial offset `z` from
/// the apex, distance `rho` >= 0 from the axis) to the nappe of the double
/// cone that does not carry the solid. The solid's nappe satisfies
/// slope * z >= 0, so the other one is the ray from the apex with direction
/// (-sign(slope), |slope|) / sqrt(1 + slope^2).
pub(super) fn other_nappe_distance(z: f64, rho: f64, slope: f64) -> f64 {
    let norm = slope.hypot(1.);
    let (ux, uy) = (-slope.signum() / norm, slope.abs() / norm);
    let along = z * ux + rho * uy;
    if along <= 0. {
        z.hypot(rho)
    } else {
        (z * uy - rho * ux).abs()
    }
}
