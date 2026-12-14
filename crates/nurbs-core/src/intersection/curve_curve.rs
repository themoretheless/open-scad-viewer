//! Curve/curve intersection core: coincidence admission, Krawczyk isolation,
//! contact classification, and the subdivision driver (split from the hub).
use super::*;
use crate::numerics::guards::{Budget, require_finite_point};







#[derive(Clone, Copy, Debug)]
pub enum UnresolvedReason {
    ConditioningBoundary,
    ResourceBoundary,
}
#[derive(Clone, Debug)]
pub struct UnresolvedCurveIntersection {
    pub parameter_box: [f64; 4],
    pub reason: UnresolvedReason,
    pub classification: Option<ContactClass>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactClass {
    Transverse,
    OddTangency,
    EvenTangency,
    HigherOrderContact,
    UnresolvedConditioning,
    Coincident,
    PoleOrSingular,
    Boundary,
    NearCoincidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveCurveComponentKind {
    Point,
    Overlap,
}

#[derive(Clone)]
pub struct CcComponent {
    pub kind: CurveCurveComponentKind,
    pub first: f64,
    pub second: f64,
    pub first_interval: [f64; 2],
    pub second_interval: [f64; 2],
    pub point: [f64; 3],
    pub residual: f64,
    pub contact: ContactClass,
    pub multiplicity: u32,
    pub orientation: i8,
    pub reversed: bool,
    pub first_wrap: i32,
    pub second_wrap: i32,
    pub enclosure: [[f64; 2]; 3],
    pub coedge_trim: Option<brep_topology::CoedgeTrim>,
}

pub struct CurveCurveReport {
    pub components: Vec<CcComponent>,
    pub unresolved: Vec<UnresolvedCurveIntersection>,
    pub boxes_visited: usize,
    pub bernstein_excluded: usize,
    pub krawczyk_isolated: usize,
    /// Boxes excluded or shrunk by the fat-line Bézier clipping pre-filter.
    pub bezier_clipped: usize,
}





#[path = "curve_curve/box_certification.rs"]
mod box_certification;
use box_certification::*;

fn admit_coincidence(
    input: &CurveIntersectionBox<'_>,
    report: &mut CurveCurveReport,
) -> Result<bool> {
    let CurveIntersectionBox {
        first,
        second,
        ta,
        tb,
        ha,
        hb,
        floor,
    } = *input;
    if proportional_homogeneous(ha, hb, floor.max(1e-12)) {
        let pa = point3(&first.evaluate(ta[0])?.point)?;
        let pb = point3(&first.evaluate(ta[1])?.point)?;
        let qa = point3(&second.evaluate(tb[0])?.point)?;
        let qb = point3(&second.evaluate(tb[1])?.point)?;
        let forward = distance(&pa, &qa) + distance(&pb, &qb)
            <= distance(&pa, &qb) + distance(&pb, &qa) + floor;
        let reversed = !forward;
        let (sb0, sb1) = if reversed {
            (tb[1], tb[0])
        } else {
            (tb[0], tb[1])
        };
        report.components.push(CcComponent {
            kind: CurveCurveComponentKind::Overlap,
            first: ta[0],
            second: sb0,
            first_interval: ta,
            second_interval: if reversed { [tb[0], tb[1]] } else { tb },
            point: pa,
            residual: 0.,
            contact: ContactClass::Coincident,
            multiplicity: u32::MAX,
            orientation: if reversed { -1 } else { 1 },
            reversed,
            first_wrap: 0,
            second_wrap: 0,
            enclosure: enclosure_of(pa, floor),
            coedge_trim: Some(coedge_trim(ta, [sb0, sb1], [[0, 0], [0, 0]])),
        });
        return Ok(true);
    }
    let (Some(da), Some(db)) = (collinear_direction(ha), collinear_direction(hb)) else {
        return Ok(false);
    };
    if norm3(cross3(da, db)) > 1e-8 {
        return Ok(false);
    }
    let origin = [
        ha[0][0] / ha[0][3],
        ha[0][1] / ha[0][3],
        ha[0][2] / ha[0][3],
    ];
    // Parallel directions do not imply a common supporting line. Require
    // every second-curve control to lie on the first supporting line before
    // projecting intervals; otherwise subdivision must establish separation.
    if hb.iter().any(|h| {
        let delta = [h[0]/h[3]-origin[0], h[1]/h[3]-origin[1], h[2]/h[3]-origin[2]];
        norm3(cross3(da, delta)) > floor.max(1e-12)
    }) {
        return Ok(false);
    }
    let dir = da;
    let mut a_params = ta.map(|t| {
        let p = point3(&first.evaluate(t).unwrap().point).unwrap();
        (t, project_line_parameter(p, origin, dir))
    });
    let mut b_params = tb.map(|u| {
        let p = point3(&second.evaluate(u).unwrap().point).unwrap();
        (u, project_line_parameter(p, origin, dir))
    });
    a_params.sort_by(|a, b| a.1.total_cmp(&b.1));
    b_params.sort_by(|a, b| a.1.total_cmp(&b.1));
    let lo = a_params[0].1.max(b_params[0].1);
    let hi = a_params[1].1.min(b_params[1].1);
    if !hi.is_finite() || hi <= lo + floor {
        return Ok(false);
    }
    // Invert endpoints by linear blend in source parameter (degree-1 exact; higher monotone collinear).
    let invert = |params: &[(f64, f64)], s: f64| {
        let (t0, s0) = params[0];
        let (t1, s1) = params[1];
        if (s1 - s0).abs() <= floor {
            t0
        } else {
            t0 + (t1 - t0) * ((s - s0) / (s1 - s0))
        }
    };
    let t0 = invert(&a_params, lo);
    let t1 = invert(&a_params, hi);
    let u0 = invert(&b_params, lo);
    let u1 = invert(&b_params, hi);
    let reversed = (u1 - u0).signum() != (t1 - t0).signum() && (u1 - u0).abs() > floor;
    let point = point3(&first.evaluate(t0)?.point)?;
    report.components.push(CcComponent {
        kind: CurveCurveComponentKind::Overlap,
        first: t0,
        second: u0,
        first_interval: [t0.min(t1), t0.max(t1)],
        second_interval: [u0.min(u1), u0.max(u1)],
        point,
        residual: 0.,
        contact: ContactClass::Coincident,
        multiplicity: u32::MAX,
        orientation: if reversed { -1 } else { 1 },
        reversed,
        first_wrap: 0,
        second_wrap: 0,
        enclosure: enclosure_of(point, floor),
        coedge_trim: Some(coedge_trim(
            [t0.min(t1), t0.max(t1)],
            [u0.min(u1), u0.max(u1)],
            [[0, 0], [0, 0]],
        )),
    });
    Ok(true)
}

fn resolve_cc_box(input: &CurveIntersectionBox<'_>, report: &mut CurveCurveReport) -> Result<()> {
    let CurveIntersectionBox {
        first,
        second,
        ta,
        tb,
        ha: _,
        hb: _,
        floor,
    } = *input;
    let tm = (ta[0] + ta[1]) * 0.5;
    let um = (tb[0] + tb[1]) * 0.5;
    let a_box = curve_box(first, ta)?;
    let b_box = curve_box(second, tb)?;
    if crate::distance_bounds::box_distance(&a_box, &b_box)?.0 > floor {
        return Ok(());
    }
    let pa = point3(&first.evaluate(tm)?.point)?;
    let pb = point3(&second.evaluate(um)?.point)?;
    let residual = distance(&pa, &pb);
    // Endpoint / knot corner ownership.
    for &t in &ta {
        for &u in &tb {
            if !owns_parameter(ta[0], ta[1], first.domain()[1], t)
                || !owns_parameter(tb[0], tb[1], second.domain()[1], u)
            {
                continue;
            }
            let qa = point3(&first.evaluate(t)?.point)?;
            let qb = point3(&second.evaluate(u)?.point)?;
            let r = distance(&qa, &qb);
            if r <= floor {
                let contact = contact_class(first, second, t, u, floor)?;
                if contact == ContactClass::UnresolvedConditioning {
                    report.unresolved.push(UnresolvedCurveIntersection {
                        parameter_box: [ta[0], ta[1], tb[0], tb[1]],
                        reason: UnresolvedReason::ConditioningBoundary,
                        classification: Some(contact),
                    });
                    return Ok(());
                }
                let multiplicity = match contact {
                    ContactClass::Transverse => 1,
                    ContactClass::OddTangency => 1,
                    ContactClass::EvenTangency => 2,
                    ContactClass::HigherOrderContact => 3,
                    ContactClass::PoleOrSingular => 0,
                    _ => 1,
                };
                push_point(
                    report,
                    CcComponent {
                        kind: CurveCurveComponentKind::Point,
                        first: t,
                        second: u,
                        first_interval: ta,
                        second_interval: tb,
                        point: std::array::from_fn(|i| (qa[i] + qb[i]) * 0.5),
                        residual: r,
                        contact: if t == first.domain()[0]
                            || t == first.domain()[1]
                            || u == second.domain()[0]
                            || u == second.domain()[1]
                        {
                            ContactClass::Boundary
                        } else {
                            contact
                        },
                        multiplicity,
                        orientation: 1,
                        reversed: false,
                        first_wrap: 0,
                        second_wrap: 0,
                        enclosure: enclosure_of(qa, next_up(r.max(floor))),
                        coedge_trim: None,
                    },
                );
                return Ok(());
            }
        }
    }
    if residual > floor {
        report.unresolved.push(UnresolvedCurveIntersection {
            parameter_box: [ta[0], ta[1], tb[0], tb[1]],
            reason: UnresolvedReason::ConditioningBoundary,
            classification: Some(ContactClass::NearCoincidence),
        });
        return Ok(());
    }
    if let Some((t, u)) = krawczyk_cc(first, second, ta, tb, floor)?
        && owns_parameter(ta[0], ta[1], first.domain()[1], t)
        && owns_parameter(tb[0], tb[1], second.domain()[1], u)
    {
        report.krawczyk_isolated += 1;
        let qa = point3(&first.evaluate(t)?.point)?;
        let qb = point3(&second.evaluate(u)?.point)?;
        let r = distance(&qa, &qb);
        let contact = contact_class(first, second, t, u, floor)?;
        if contact == ContactClass::UnresolvedConditioning {
            report.unresolved.push(UnresolvedCurveIntersection {
                parameter_box: [ta[0], ta[1], tb[0], tb[1]],
                reason: UnresolvedReason::ConditioningBoundary,
                classification: None,
            });
            return Ok(());
        }
        let multiplicity = match contact {
            ContactClass::EvenTangency => 2,
            ContactClass::HigherOrderContact => 3,
            ContactClass::PoleOrSingular => 0,
            _ => 1,
        };
        let orientation = {
            let sine = tangent_sine(first, second, t, u)?;
            if sine > TRANSVERSE_SINE {
                let va = curve_tangents(first, t)?
                    .into_iter()
                    .next()
                    .unwrap_or([1., 0., 0.]);
                let vb = curve_tangents(second, u)?
                    .into_iter()
                    .next()
                    .unwrap_or([0., 1., 0.]);
                let c = cross3(va, vb);
                if c[2] >= 0. { 1 } else { -1 }
            } else {
                0
            }
        };
        push_point(
            report,
            CcComponent {
                kind: CurveCurveComponentKind::Point,
                first: t,
                second: u,
                first_interval: ta,
                second_interval: tb,
                point: std::array::from_fn(|i| (qa[i] + qb[i]) * 0.5),
                residual: r,
                contact,
                multiplicity,
                orientation,
                reversed: false,
                first_wrap: 0,
                second_wrap: 0,
                enclosure: enclosure_of(qa, next_up(r.max(floor))),
                coedge_trim: None,
            },
        );
        return Ok(());
    }
    let contact = contact_class(first, second, tm, um, floor)?;
    if matches!(
        contact,
        ContactClass::OddTangency | ContactClass::EvenTangency | ContactClass::HigherOrderContact
    ) {
        let multiplicity = if contact == ContactClass::EvenTangency {
            2
        } else if contact == ContactClass::HigherOrderContact {
            3
        } else {
            1
        };
        push_point(
            report,
            CcComponent {
                kind: CurveCurveComponentKind::Point,
                first: tm,
                second: um,
                first_interval: ta,
                second_interval: tb,
                point: std::array::from_fn(|i| (pa[i] + pb[i]) * 0.5),
                residual,
                contact,
                multiplicity,
                orientation: 0,
                reversed: false,
                first_wrap: 0,
                second_wrap: 0,
                enclosure: enclosure_of(pa, next_up(residual.max(floor))),
                coedge_trim: None,
            },
        );
        return Ok(());
    }
    report.unresolved.push(UnresolvedCurveIntersection {
        parameter_box: [ta[0], ta[1], tb[0], tb[1]],
        reason: UnresolvedReason::ConditioningBoundary,
        classification: Some(contact),
    });
    Ok(())
}

/// Certified general NURBS curve/curve intersection.
pub struct CurveCurveIntersection {
    pub report: CurveCurveReport,
    pub tolerance: ToleranceContext,
}

pub fn intersect_curve_curve_report(
    first: &Curve,
    second: &Curve,
    tolerance: Option<ToleranceContext>,
) -> Result<CurveCurveIntersection> {
    intersect_curve_curve_bounded_report(first,second,tolerance,MAX_BOXES)
}

pub fn intersect_curve_curve_bounded_report(
    first: &Curve,
    second: &Curve,
    tolerance: Option<ToleranceContext>,
    max_boxes: usize,
) -> Result<CurveCurveIntersection> {
    check((1..=MAX_BOXES).contains(&max_boxes),"Curve intersection needs 1..8192 boxes")?;

    intersect_curve_curve_report_with_clip_bounded(first, second, tolerance, CLIP_ROUNDS_PER_BOX, max_boxes)
}

/// Per-box fat-line clip round budget for the production entry point.
#[path = "curve_curve/helpers.rs"]
mod helpers;
use helpers::{
    ClipDecision, CurveIntersectionBox, CurveSpanPending, box_geometry, clip_decision,
    collinear_direction, contact_class, hulls_disjoint, make_box, project_line_parameter,
    proportional_homogeneous, push_point, span_hull, tangent_sine,
};

const CLIP_ROUNDS_PER_BOX: usize = 16;





#[cfg(test)]
/// Test/diagnostic entry: `clip_budget == 0` disables the fat-line pre-filter
/// so the unclipped subdivision path can be A/B compared against the fast one.
#[cfg_attr(not(test), allow(dead_code, reason = "called only by tests"))]
pub(crate) fn intersect_curve_curve_report_with_clip(
    first: &Curve,
    second: &Curve,
    tolerance: Option<ToleranceContext>,
    clip_budget: usize,
) -> Result<CurveCurveIntersection> {
    intersect_curve_curve_report_with_clip_bounded(first,second,tolerance,clip_budget,MAX_BOXES)
}

fn intersect_curve_curve_report_with_clip_bounded(
    first: &Curve,
    second: &Curve,
    tolerance: Option<ToleranceContext>,
    clip_budget: usize,
    max_boxes: usize,
) -> Result<CurveCurveIntersection> {
    admit_curve(first)?;
    admit_curve(second)?;
    let tolerance = context(tolerance);
    let floor = tolerance.parametric_bounds().floor.max(1e-12);
    let dist_floor = tolerance.spatial_bounds().absolute_mm.max(1e-9);
    let (first_open, _period_a, wrap_a) = unwrap_periodic_curve(first)?;
    let (second_open, _period_b, wrap_b) = unwrap_periodic_curve(second)?;
    let mut report = CurveCurveReport {
        components: Vec::new(),
        unresolved: Vec::new(),
        boxes_visited: 0,
        bernstein_excluded: 0,
        krawczyk_isolated: 0,
        bezier_clipped: 0,
    };
    // `spans` decomposes the curve into Bezier pieces; compute each list and
    // each span's Bernstein hull once, then share them across every span pair.
    let first_spans = spans(&first_open)?;
    let second_spans = spans(&second_open)?;
    let first_nets = first_spans
        .iter()
        .map(|&ta| span_hull(&first_open, ta))
        .collect::<Result<Vec<_>>>()?;
    let second_nets = second_spans
        .iter()
        .map(|&tb| span_hull(&second_open, tb))
        .collect::<Result<Vec<_>>>()?;
    let mut pending: std::collections::VecDeque<CurveSpanPending> = first_spans
        .iter()
        .copied()
        .zip(&first_nets)
        .flat_map(|(ta, net_a)| {
            second_spans
                .iter()
                .copied()
                .zip(&second_nets)
                .map(move |(tb, net_b)| (ta, tb, Some(net_a.clone()), Some(net_b.clone()), 0))
        })
        .collect();
    check(
        pending.len() <= MAX_SPANS,
        "Span-pair resource exceeded before subdivision",
    )?;
    // Unified runaway insurance (item 1065): pops are bounded by the initial
    // span pairs plus at most four split children and one clip requeue per
    // counted box. max_boxes keeps its unresolved-entry semantics.
    let mut guard = Budget::new(MAX_SPANS + 5 * max_boxes + 1, 49, u64::MAX)?
        .guard("cc_subdivision");
    while let Some((ta, tb, ha, hb, depth)) = pending.pop_front() {
        guard.tick()?;
        guard.check()?;
        if report.boxes_visited >= max_boxes {
            report.unresolved.push(UnresolvedCurveIntersection {
                parameter_box: [ta[0], ta[1], tb[0], tb[1]],
                reason: UnresolvedReason::ResourceBoundary,
                classification: None,
            });
            continue;
        }
        report.boxes_visited += 1;
        // Initial span pairs carry precomputed Bernstein hulls; only
        // clip-shrunk boxes (depth >= 1, re-trimmed on this visit) lack them.
        let untouched = depth == 0;
        let (ha, hb) = match (ha, hb) {
            (Some(ha), Some(hb)) => (ha, hb),
            _ => {
                let pa = first_open.trim(ta[0], ta[1])?;
                let pb = second_open.trim(tb[0], tb[1])?;
                (homogeneous4(&pa)?, homogeneous4(&pb)?)
            }
        };
        let box_input = make_box(
            &first_open, &second_open, ta, tb, &ha, &hb, dist_floor,
        );
        // Authored-hull separation first: it is sound (the precise interval
        // enclosure is a subset of the hull) and skips the interval enclosure
        // for the many span pairs that are already clearly disjoint.
        // The trim-based Bernstein hull is already the authored convex hull of
        // the piece, so a disjoint pair here certifies exclusion. The tighter
        // interval enclosure is only worth its cost where this hull overlaps.
        let excluded = hulls_disjoint(&ha, &hb);
        // Coincidence admission only on untouched original span pairs: both
        // bisected children and clip-shrunk boxes carry depth >= 1, and their
        // re-trimmed tiny hulls can collapse into false proportional matches.
        if untouched
            && depth == 0
            && !excluded
            && admit_coincidence(&box_input, &mut report)?
        {
            continue;
        }
        if excluded {
            report.bernstein_excluded += 1;
            continue;
        }
        // Fat-line fast pre-filter (Sederberg–Nishita): exact convex-hull
        // bounds with outward rounding, so clip exclusion is as sound as the
        // Bernstein exclusion above; a shrunk box keeps every intersection.
        if clip_budget > 0 {
            match clip_decision(&first_open, &second_open, ta, tb, &ha, &hb, clip_budget)? {
                ClipDecision::Excluded => {
                    report.bezier_clipped += 1;
                    continue;
                }
                ClipDecision::Shrunk { ta, tb } => {
                    report.bezier_clipped += 1;
                    // depth + 1: clip-shrunk boxes are re-trimmed on the next
                    // visit, and coincidence admission is restricted to
                    // untouched original span pairs (depth == 0) so collapsed
                    // hulls of a tiny clip box cannot fake a Coincident overlap.
                    pending.push_back((ta, tb, None, None, depth + 1));
                    continue;
                }
                ClipDecision::Continue => {}
            }
        }
        let geom = box_geometry(ta, tb);
        let (tm, um, can_a, can_b) = (geom.tm, geom.um, geom.can_a, geom.can_b);
        if (geom.width_a <= floor && geom.width_b <= floor) || depth >= 48 || (!can_a && !can_b) {
            resolve_cc_box(&box_input, &mut report)?;
            continue;
        }
        let (al, ar) = split_homogeneous(&ha);
        let (bl, br) = split_homogeneous(&hb);
        let a_side: Vec<([f64; 2], Vec<[f64; 4]>)> = if can_a {
            vec![([ta[0], tm], al), ([tm, ta[1]], ar)]
        } else {
            vec![(ta, ha.clone())]
        };
        let b_side: Vec<([f64; 2], Vec<[f64; 4]>)> = if can_b {
            vec![([tb[0], um], bl), ([um, tb[1]], br)]
        } else {
            vec![(tb, hb.clone())]
        };
        for (ta2, h) in &a_side {
            for (tb2, g) in &b_side {
                pending.push_back((*ta2, *tb2, Some(h.clone()), Some(g.clone()), depth + 1));
            }
        }
    }
    for component in &mut report.components {
        component.first_wrap = if first.periodic { wrap_a } else { 0 };
        component.second_wrap = if second.periodic { wrap_b } else { 0 };
    }
    report.components.sort_by(|a, b| {
        a.first
            .total_cmp(&b.first)
            .then(a.second.total_cmp(&b.second))
    });
    // Merge point events whose isolating intervals touch or parameters agree within floor.
    {
        let n = report.components.len();
        let mut keep = vec![true; n];
        for i in 0..n {
            if report.components[i].kind != CurveCurveComponentKind::Point || !keep[i] {
                continue;
            }
            for j in i + 1..n {
                if report.components[j].kind != CurveCurveComponentKind::Point || !keep[j] {
                    continue;
                }
                let a = &report.components[i];
                let b = &report.components[j];
                let touch = a.first_interval[0] <= b.first_interval[1]
                    && b.first_interval[0] <= a.first_interval[1]
                    && a.second_interval[0] <= b.second_interval[1]
                    && b.second_interval[0] <= a.second_interval[1];
                let near =
                    (a.first - b.first).abs() <= floor && (a.second - b.second).abs() <= floor;
                if touch || near {
                    if b.residual < a.residual {
                        keep[i] = false;
                    } else {
                        keep[j] = false;
                    }
                }
            }
        }
        let mut merged = Vec::new();
        for (index, component) in report.components.into_iter().enumerate() {
            if keep[index] {
                merged.push(component);
            }
        }
        report.components = merged;
    }
    Ok(CurveCurveIntersection { report, tolerance })
}

#[cfg(test)]
#[path = "curve_curve/tests/guard_tests_integration.rs"]
mod guard_tests;
