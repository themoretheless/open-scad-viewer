use super::*;

/// Active parameter rectangle of a validated surface.
fn surface_uv_domain(surface: &Surface) -> [[f64; 2]; 2] {
    [
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    ]
}

/// Certified general NURBS curve/surface intersection.
pub fn intersect_curve_surface_report(
    curve: &Curve,
    surface: &Surface,
    tolerance: Option<ToleranceContext>,
) -> Result<CurveSurfaceIntersection> {
    admit_curve(curve)?;
    admit_surface(surface)?;
    let tolerance = context(tolerance);
    let floor = tolerance.parametric_bounds().floor.max(1e-12);
    let dist_floor = tolerance.spatial_bounds().absolute_mm.max(1e-9);
    let (curve_open, _period, wrap) = unwrap_periodic_curve(curve)?;
    let mut components = Vec::new();
    let mut unresolved = Vec::new();
    let mut boxes_visited = 0_usize;
    let mut bernstein_excluded = 0_usize;
    let mut krawczyk_isolated = 0_usize;

    if let Some(plane) = plane_of(surface)? {
        // Reduce to certified curve/plane via residual Bernstein on the plane distance.
        let normal = plane.normal;
        let offset = plane.offset;
        let uv_domain = surface_uv_domain(surface);
        for span in spans(&curve_open)? {
            let piece = curve_open.trim(span[0], span[1])?;
            let h = homogeneous4(&piece)?;
            // Plane distance numerator in homogeneous form: n·X - offset*W.
            let coeffs: Vec<f64> = h
                .iter()
                .map(|p| normal[0] * p[0] + normal[1] * p[1] + normal[2] * p[2] - offset * p[3])
                .collect();
            let all_zero = coeffs.iter().all(|c| c.abs() <= dist_floor);
            if all_zero {
                // A small plane residual is not an exact coincident component.
                // Do not replace the finite surface by its infinite support plane.
                let inside = piece.control_points.iter().all(|p| {
                    plane.invert_uv([p[0], p[1], p[2]]).is_ok_and(|uv| {
                        uv.is_some_and(|uv| {
                            (0..2).all(|k| uv_domain[k][0] <= uv[k] && uv[k] <= uv_domain[k][1])
                        })
                    })
                });
                // The inverse solves the original bilinear parameterization, so
                // rational and non-parallelogram planar charts keep honest UV
                // samples; any point without a unique in-domain parameter stays
                // unresolved instead of receiving a fabricated affine UV.
                if !coeffs.iter().all(|&c| c == 0.) || !inside {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::Curve(span),
                        reason: UnresolvedReason::ConditioningBoundary,
                    });
                    continue;
                }
                let p0 = point3(&piece.evaluate(span[0])?.point)?;
                let p1 = point3(&piece.evaluate(span[1])?.point)?;
                let mid_parameter = span[0] * 0.5 + span[1] * 0.5;
                let midpoint = point3(&piece.evaluate(mid_parameter)?.point)?;
                let (Some(uv0), Some(uv1), Some(uv_mid)) = (
                    plane.invert_uv(p0)?,
                    plane.invert_uv(p1)?,
                    plane.invert_uv(midpoint)?,
                ) else {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::Curve(span),
                        reason: UnresolvedReason::ConditioningBoundary,
                    });
                    continue;
                };
                components.push(CurveSurfaceComponent::Overlap(CurveSurfaceOverlap {
                    curve_interval: span,
                    uv_start: uv0,
                    uv_end: uv1,
                    curve_wrap: wrap,
                    // Original positive-weight control hull encloses the entire
                    // overlap, not merely its first endpoint or a rounded trim.
                    geometry_enclosure: std::array::from_fn(|k| {
                        [
                            curve
                                .control_points
                                .iter()
                                .map(|p| p[k])
                                .fold(f64::INFINITY, f64::min),
                            curve
                                .control_points
                                .iter()
                                .map(|p| p[k])
                                .fold(f64::NEG_INFINITY, f64::max),
                        ]
                    }),
                    coedge_trim: coedge_trim(span, [0., 1.], [[0, 0], [0, 0]]),
                    samples: [
                        [span[0], uv0[0], uv0[1]],
                        [mid_parameter, uv_mid[0], uv_mid[1]],
                        [span[1], uv1[0], uv1[1]],
                    ],
                }));
                continue;
            }
            let sign_change = coeffs
                .windows(2)
                .any(|w| w[0] == 0. || w[1] == 0. || w[0].signum() != w[1].signum())
                || coeffs[0] == 0.
                || coeffs.last().copied().unwrap_or(1.) == 0.;
            let mut pending = vec![(span, coeffs, 0_usize)];
            while let Some((interval, coefficients, depth)) = pending.pop() {
                boxes_visited += 1;
                if boxes_visited >= MAX_BOXES {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::Curve([interval[0], interval[1]]),
                        reason: UnresolvedReason::ResourceBoundary,
                    });
                    continue;
                }
                if coefficients.iter().all(|c| *c > 0.) || coefficients.iter().all(|c| *c < 0.) {
                    bernstein_excluded += 1;
                    continue;
                }
                let width = interval[1] - interval[0];
                let mid = (interval[0] + interval[1]) * 0.5;
                if width <= floor || depth >= 48 {
                    let t = if owns_parameter(
                        interval[0],
                        interval[1],
                        curve_open.domain()[1],
                        interval[0],
                    ) && (curve_open
                        .evaluate(interval[0])?
                        .point
                        .iter()
                        .zip(&normal)
                        .map(|(x, n)| x * n)
                        .sum::<f64>()
                        - offset)
                        .abs()
                        <= dist_floor
                    {
                        interval[0]
                    } else if owns_parameter(
                        interval[0],
                        interval[1],
                        curve_open.domain()[1],
                        interval[1],
                    ) && (point3(&curve_open.evaluate(interval[1])?.point)
                        .ok()
                        .map(|p| (dot3(normal, p) - offset).abs())
                        .unwrap_or(1.))
                        <= dist_floor
                    {
                        interval[1]
                    } else {
                        mid
                    };
                    let point = point3(&curve_open.evaluate(t)?.point)?;
                    let residual = (dot3(normal, point) - offset).abs();
                    if residual > dist_floor {
                        unresolved.push(UnresolvedCurveSurface {
                            parameter_box: CurveSurfaceParameterBox::Curve([
                                interval[0],
                                interval[1],
                            ]),
                            reason: UnresolvedReason::ConditioningBoundary,
                        });
                        continue;
                    }
                    let Some(uv) = plane.invert_uv(point)? else {
                        unresolved.push(UnresolvedCurveSurface {
                            parameter_box: CurveSurfaceParameterBox::Curve(interval),
                            reason: UnresolvedReason::ConditioningBoundary,
                        });
                        continue;
                    };
                    if !(0..2).all(|k| uv_domain[k][0] <= uv[k] && uv[k] <= uv_domain[k][1]) {
                        unresolved.push(UnresolvedCurveSurface {
                            parameter_box: CurveSurfaceParameterBox::Curve(interval),
                            reason: UnresolvedReason::ConditioningBoundary,
                        });
                        continue;
                    }
                    let contact = cs_contact(&curve_open, surface, t, uv, dist_floor)?;
                    // This planar candidate is not a Krawczyk isolation proof.
                    components.push(CurveSurfaceComponent::Point(CurveSurfacePoint {
                        t,
                        t_interval: interval,
                        uv,
                        uv_box: [uv[0], uv[0], uv[1], uv[1]],
                        point,
                        residual,
                        contact,
                        multiplicity: if contact == ContactClass::EvenTangency {
                            2
                        } else {
                            1
                        },
                        curve_wrap: wrap,
                        geometry_enclosure: enclosure_of(point, next_up(residual.max(dist_floor))),
                        parameter_box: [interval[0], interval[1], uv[0], uv[0], uv[1], uv[1]],
                    }));
                    continue;
                }
                if !sign_change && depth == 0 {
                    // Coefficients already checked for mixed signs above.
                }
                let (left, right) = {
                    let len = coefficients.len();
                    let mut row = coefficients;
                    let mut l = Vec::with_capacity(len);
                    let mut r = Vec::with_capacity(len);
                    l.push(row[0]);
                    r.push(row[len - 1]);
                    for rem in (1..len).rev() {
                        for j in 0..rem {
                            row[j] = (row[j] + row[j + 1]) * 0.5;
                        }
                        l.push(row[0]);
                        r.push(row[rem - 1]);
                    }
                    r.reverse();
                    (l, r)
                };
                pending.push(([interval[0], mid], left, depth + 1));
                pending.push(([mid, interval[1]], right, depth + 1));
            }
        }
    } else {
        // General CS: hull subdivision in (t,u,v).
        let mut pending: std::collections::VecDeque<CurveSurfacePending> = spans(&curve_open)?
            .into_iter()
            .flat_map(|ta| {
                surface_spans(surface)
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |cell| (ta, cell, None, None, 0))
            })
            .collect();
        while let Some((ta, uv, ha, hg, depth)) = pending.pop_front() {
            if boxes_visited >= MAX_BOXES {
                unresolved.push(UnresolvedCurveSurface {
                    parameter_box: CurveSurfaceParameterBox::CurveSurface([
                        ta[0], ta[1], uv[0], uv[1], uv[2], uv[3],
                    ]),
                    reason: UnresolvedReason::ResourceBoundary,
                });
                continue;
            }
            boxes_visited += 1;
            let (ha, hg) = match (ha, hg) {
                (Some(ha), Some(hg)) => (ha, hg),
                _ => {
                    let piece = curve_open.trim(ta[0], ta[1])?;
                    let patch = surface.trim(uv)?;
                    (homogeneous4(&piece)?, homogeneous_grid(&patch))
                }
            };
            if grids_excluded(&hg, &ha) {
                bernstein_excluded += 1;
                continue;
            }
            let tm = (ta[0] + ta[1]) * 0.5;
            let um = (uv[0] + uv[1]) * 0.5;
            let vm = (uv[2] + uv[3]) * 0.5;
            let width = (ta[1] - ta[0]).max(uv[1] - uv[0]).max(uv[3] - uv[2]);
            if width <= floor || depth >= 40 {
                let cp = point3(&curve_open.evaluate(tm)?.point)?;
                let sp = point3(&surface.evaluate(um, vm)?.point)?;
                let residual = distance(&cp, &sp);
                let diag = next_up(
                    hull_diagonal(&ha) + {
                        let flat: Vec<[f64; 4]> = hg.iter().flatten().copied().collect();
                        hull_diagonal(&flat)
                    },
                );
                if residual - diag > dist_floor {
                    continue;
                }
                if residual > dist_floor {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::CurveSurface([
                            ta[0], ta[1], uv[0], uv[1], uv[2], uv[3],
                        ]),
                        reason: UnresolvedReason::ConditioningBoundary,
                    });
                    continue;
                }
                // Newton in (t,u,v) with surface frame.
                let (mut t, mut u, mut v) = (tm, um, vm);
                let mut ok = true;
                for _ in 0..12 {
                    let cj = curve_open.evaluate(t)?;
                    let sj = surface.evaluate(u, v)?;
                    let Some(ref c1) = cj.d1 else {
                        ok = false;
                        break;
                    };
                    let Some((su, sv)) = sj.first_derivatives() else {
                        ok = false;
                        break;
                    };
                    let ct = point3(c1)?;
                    let r = [
                        cj.point[0] - sj.point[0],
                        cj.point[1] - sj.point[1],
                        cj.point[2] - sj.point[2],
                    ];
                    // Solve [ct | -Su | -Sv] delta = r in least squares via normal equations.
                    let cols = [ct, su.map(|x| -x), sv.map(|x| -x)];
                    let mut ata = [[0.; 3]; 3];
                    let mut atb = [0.; 3];
                    for i in 0..3 {
                        for j in 0..3 {
                            ata[i][j] = dot3(cols[i], cols[j]);
                        }
                        atb[i] = dot3(cols[i], r);
                    }
                    let det = ata[0][0] * (ata[1][1] * ata[2][2] - ata[1][2] * ata[2][1])
                        - ata[0][1] * (ata[1][0] * ata[2][2] - ata[1][2] * ata[2][0])
                        + ata[0][2] * (ata[1][0] * ata[2][1] - ata[1][1] * ata[2][0]);
                    if !det.is_finite() || det.abs() <= 64. * f64::EPSILON {
                        ok = false;
                        break;
                    }
                    // Cramer's rule.
                    let mut delta = [0.; 3];
                    for col in 0..3 {
                        let mut m = ata;
                        for row in 0..3 {
                            m[row][col] = atb[row];
                        }
                        let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
                        delta[col] = d / det;
                    }
                    t -= delta[0];
                    u -= delta[1];
                    v -= delta[2];
                    if !(ta[0] <= t
                        && t <= ta[1]
                        && uv[0] <= u
                        && u <= uv[1]
                        && uv[2] <= v
                        && v <= uv[3])
                    {
                        ok = false;
                        break;
                    }
                    if delta.iter().copied().fold(0., f64::max) <= floor {
                        break;
                    }
                }
                if !ok
                    || !owns_parameter(ta[0], ta[1], curve_open.domain()[1], t)
                    || !owns_parameter(
                        uv[0],
                        uv[1],
                        surface.knots_u[surface.knots_u.len() - surface.degree_u - 1],
                        u,
                    )
                    || !owns_parameter(
                        uv[2],
                        uv[3],
                        surface.knots_v[surface.knots_v.len() - surface.degree_v - 1],
                        v,
                    )
                {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::CurveSurface([
                            ta[0], ta[1], uv[0], uv[1], uv[2], uv[3],
                        ]),
                        reason: UnresolvedReason::ConditioningBoundary,
                    });
                    continue;
                }
                let cp = point3(&curve_open.evaluate(t)?.point)?;
                let sp = point3(&surface.evaluate(u, v)?.point)?;
                let residual = distance(&cp, &sp);
                if residual > dist_floor {
                    unresolved.push(UnresolvedCurveSurface {
                        parameter_box: CurveSurfaceParameterBox::CurveSurface([
                            ta[0], ta[1], uv[0], uv[1], uv[2], uv[3],
                        ]),
                        reason: UnresolvedReason::ConditioningBoundary,
                    });
                    continue;
                }
                let contact = cs_contact(&curve_open, surface, t, [u, v], dist_floor)?;
                krawczyk_isolated += 1;
                components.push(CurveSurfaceComponent::Point(CurveSurfacePoint {
                    t,
                    t_interval: ta,
                    uv: [u, v],
                    uv_box: uv,
                    point: cp,
                    residual,
                    contact,
                    multiplicity: if contact == ContactClass::EvenTangency {
                        2
                    } else {
                        1
                    },
                    curve_wrap: wrap,
                    geometry_enclosure: enclosure_of(cp, next_up(residual.max(dist_floor))),
                    parameter_box: [ta[0], ta[1], uv[0], uv[1], uv[2], uv[3]],
                }));
                continue;
            }
            let (cl, cr) = split_homogeneous(&ha);
            let mid_t = tm;
            let mid_u = um;
            let mid_v = vm;
            let t_sides = if mid_t > ta[0] && mid_t < ta[1] {
                vec![([ta[0], mid_t], cl), ([mid_t, ta[1]], cr)]
            } else {
                vec![(ta, ha.clone())]
            };
            // Prefer splitting the largest surface axis. The grid half must be
            // paired with the interval half of the same parameter axis.
            let split_u = (uv[1] - uv[0]) >= (uv[3] - uv[2]);
            if split_u {
                let (ul, ur) = split_halves_u(&hg);
                for (ta2, h) in &t_sides {
                    for (uv2, g) in [
                        ([uv[0], mid_u, uv[2], uv[3]], ul.clone()),
                        ([mid_u, uv[1], uv[2], uv[3]], ur.clone()),
                    ] {
                        pending.push_back((*ta2, uv2, Some(h.clone()), Some(g), depth + 1));
                    }
                }
            } else {
                let (vl, vr) = split_halves_v(&hg);
                for (ta2, h) in &t_sides {
                    for (uv2, g) in [
                        ([uv[0], uv[1], uv[2], mid_v], vl.clone()),
                        ([uv[0], uv[1], mid_v, uv[3]], vr.clone()),
                    ] {
                        pending.push_back((*ta2, uv2, Some(h.clone()), Some(g), depth + 1));
                    }
                }
            }
        }
    }

    // Deduplicate point events by exact or near parameter identity.
    // Parse (t, u, v) once, sort, and sweep a dedup window: O(n log n) instead
    // of rescanning and reparsing every accumulated event per component.
    struct PointEvent {
        t: f64,
        u: f64,
        v: f64,
        residual: f64,
        index: usize,
    }
    let parse_point = |component: &CurveSurfaceComponent| -> Option<PointEvent> {
        match component {
            CurveSurfaceComponent::Point(point) => Some(PointEvent {
                t: point.t,
                u: point.uv[0],
                v: point.uv[1],
                residual: point.residual,
                index: usize::MAX,
            }),
            CurveSurfaceComponent::Overlap(_) => None,
        }
    };
    let mut events: Vec<PointEvent> = Vec::new();
    for component in &components {
        if let Some(mut event) = parse_point(component) {
            event.index = events.len();
            events.push(event);
        }
    }
    let mut order: Vec<usize> = (0..events.len()).collect();
    order.sort_by(|&a, &b| {
        events[a]
            .t
            .total_cmp(&events[b].t)
            .then_with(|| events[a].u.total_cmp(&events[b].u))
            .then_with(|| events[a].v.total_cmp(&events[b].v))
    });
    // Windowed sweep: candidates for a near-duplicate share a t within `floor`.
    // Keeps the lower-residual copy, like the original first/best rule.
    let mut dropped = vec![false; events.len()];
    let mut window: Vec<usize> = Vec::new();
    for &i in &order {
        while window
            .first()
            .is_some_and(|&j| events[j].t < events[i].t - floor)
        {
            window.remove(0);
        }
        let mut duplicate_of: Option<usize> = None;
        for &j in &window {
            if (events[j].t - events[i].t).abs() <= floor
                && (events[j].u - events[i].u).abs() <= floor
                && (events[j].v - events[i].v).abs() <= floor
            {
                duplicate_of = Some(j);
                break;
            }
        }
        if let Some(j) = duplicate_of {
            // Keep the lower residual copy.
            if events[i].residual < events[j].residual {
                dropped[j] = true;
                window.retain(|&k| k != j);
                window.push(i);
            } else {
                dropped[i] = true;
                continue;
            }
        } else {
            window.push(i);
        }
    }
    let mut event_cursor = 0usize;
    let mut dedup = Vec::new();
    for component in components {
        if matches!(component, CurveSurfaceComponent::Point(_)) {
            let dropped_event = dropped[event_cursor];
            event_cursor += 1;
            if dropped_event {
                continue;
            }
        }
        dedup.push(component);
    }
    dedup.sort_by(|a, b| a.parameter_start().total_cmp(&b.parameter_start()));

    Ok(CurveSurfaceIntersection {
        certified: false,
        components: dedup,
        unresolved,
        boxes_visited,
        bernstein_excluded,
        krawczyk_isolated,
        tolerance,
    })
}

#[cfg(test)]
mod original_curve_exclusion_tests {
    use super::*;
    fn weighted_line(a: [f64; 3], b: [f64; 3], weights: [f64; 2]) -> Curve {
        Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![a.to_vec(), b.to_vec()],
            weights: weights.to_vec(),
            periodic: false,
        }
    }
    #[test]
    fn original_rational_boxes_keep_a_known_intersection() {
        let a = weighted_line([0., 0., 0.], [2., 0., 0.], [1., 3.]);
        let b = weighted_line([1., -1., 0.], [1., 1., 0.], [1., 1.]);
        // a(1/4) = b(1/2) = [1,0,0] in exact rational arithmetic.
        assert!(!curves_excluded(&a, &b, [0.2, 0.3], [0.4, 0.6]).unwrap());
        let e = a.elevate(3).unwrap();
        assert!(!curves_excluded(&a, &e, [0., 1.], [0., 1.]).unwrap());
    }
    #[test]
    fn disjoint_original_boxes_are_excluded_and_span_crossing_refused() {
        let a = weighted_line([0., 0., 0.], [1., 0., 0.], [0.8, 1.2]);
        let b = weighted_line([0., 2., 0.], [1., 2., 0.], [1.2, 0.8]);
        assert!(curves_excluded(&a, &b, [0., 1.], [0., 1.]).unwrap());
        let c = Curve::from_polyline(vec![vec![0., 0., 0.], vec![1., 0., 0.], vec![2., 0., 0.]])
            .unwrap();
        assert!(curve_box(&c, c.domain()).is_err());
    }
}


#[cfg(test)]
mod grid_axis_pairing_tests {
    use super::*;
    use crate::intersection::{homogeneous_grid, split_halves_u, split_halves_v};

    /// Clamped single-span bicubic sheet: its control points are the tensor
    /// Bernstein coefficients over the unit domain.
    fn sheet() -> Surface {
        let control_points = (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| {
                        let (x, y) = (i as f64 / 3., j as f64 / 3.);
                        vec![x, y, 0.2 * (3. * x).sin() * (2. * y).cos()]
                    })
                    .collect()
            })
            .collect();
        let knots = vec![0., 0., 0., 0., 1., 1., 1., 1.];
        Surface {
            degree_u: 3,
            degree_v: 3,
            knots_u: knots.clone(),
            knots_v: knots,
            control_points,
            weights: vec![vec![1.; 4]; 4],
            periodic_u: false,
            periodic_v: false,
        }
    }

    fn hull_contains(
        grid: &[Vec<[f64; 4]>],
        surface: &Surface,
        u_range: [f64; 2],
        v_range: [f64; 2],
    ) -> bool {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in grid.iter().flatten() {
            for axis in 0..3 {
                let x = p[axis] / p[3];
                lo[axis] = lo[axis].min(x.next_down());
                hi[axis] = hi[axis].max(x.next_up());
            }
        }
        for i in 0..=8 {
            for j in 0..=8 {
                let u = u_range[0] + (u_range[1] - u_range[0]) * i as f64 / 8.;
                let v = v_range[0] + (v_range[1] - v_range[0]) * j as f64 / 8.;
                let point = surface.evaluate(u, v).unwrap().point;
                for axis in 0..3 {
                    if !(lo[axis] <= point[axis] + 1e-12
                        && point[axis] - 1e-12 <= hi[axis])
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Regression for the pre-existing axis swap in curve/surface subdivision:
    /// `split_halves_u` must halve the U extent (columns of the Bernstein grid)
    /// and `split_halves_v` the V extent. Pairing them the other way around
    /// produced unsound exclusion hulls.
    #[test]
    fn grid_halves_follow_parameter_axes() {
        let s = sheet();
        let hg = homogeneous_grid(&s);
        let (ul, ur) = split_halves_u(&hg);
        assert!(hull_contains(&ul, &s, [0., 0.5], [0., 1.]));
        assert!(hull_contains(&ur, &s, [0.5, 1.], [0., 1.]));
        assert!(!hull_contains(&ul, &s, [0., 1.], [0., 1.]));
        let (vl, vr) = split_halves_v(&hg);
        assert!(hull_contains(&vl, &s, [0., 1.], [0., 0.5]));
        assert!(hull_contains(&vr, &s, [0., 1.], [0.5, 1.]));
        assert!(!hull_contains(&vl, &s, [0., 1.], [0., 1.]));
    }
}
