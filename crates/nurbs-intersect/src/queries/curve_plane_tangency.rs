//! Certified classification of tangential curve/plane contacts.
//!
//! The signed plane distance of a positive-weight rational span has the sign
//! of the homogeneous Bernstein polynomial `f(s) = sum w_i (n.P_i - d) B_i(s)`.
//! Its coefficients are formed exactly as floating-point expansions from the
//! trimmed span data, and every later step (dyadic halving, forward
//! differences, endpoint values) is exact, so all sign decisions below are
//! proofs about that polynomial, not samples.
//!
//! On a box where the m-th derivative has strictly one-signed Bernstein
//! coefficients, Rolle bounds the roots by m (with multiplicity). Exact
//! endpoint zeros carry their multiplicity (first non-vanishing derivative);
//! the remaining interior budget `r` together with the sign parity just inside
//! the endpoints settles the box when `r <= 1`. Otherwise the box is halved.
//! The original-span solver handles non-dyadic contacts and multi-span
//! sources. The expansion path below is a fallback for an unmodified Bezier
//! span only, with no rounded knot insertion or plane scaling.
use super::*;

use crate::exact_expansion::{Expansion, add, finite, grow, neg, scale, sign};

fn exact_coefficients(curve: &Curve, plane: Plane) -> Option<Vec<Expansion>> {
    let mut out = Vec::with_capacity(curve.control_points.len());
    for (point, &weight) in curve.control_points.iter().zip(&curve.weights) {
        let mut e: Expansion = grow(&[], -plane.offset);
        for (n, x) in plane.normal.into_iter().zip(point) {
            e = add(&e, &scale(&[*x], n));
        }
        let e = scale(&e, weight);
        if !finite(&e) {
            return None;
        }
        out.push(e);
    }
    Some(out)
}
fn halve(c: &[Expansion]) -> Option<(Vec<Expansion>, Vec<Expansion>)> {
    let n = c.len();
    let mut row = c.to_vec();
    let mut left = vec![row.first()?.clone()];
    let mut right = vec![row.last()?.clone()];
    for len in (1..n).rev() {
        for i in 0..len {
            row[i] = scale(&add(&row[i], &row[i + 1]), 0.5);
            if !finite(&row[i]) {
                return None;
            }
        }
        left.push(row[0].clone());
        right.push(row[len - 1].clone());
    }
    right.reverse();
    Some((left, right))
}
/// Forward differences: signs of the successive derivative Bernstein
/// coefficients (positive degree/width factors dropped).
fn differences(c: &[Expansion]) -> Vec<Vec<Expansion>> {
    let mut all = vec![c.to_vec()];
    while let Some(last) = all.last().filter(|row| row.len() > 1) {
        all.push(last.windows(2).map(|w| add(&w[1], &neg(&w[0]))).collect());
    }
    all
}
/// Multiplicity of an endpoint zero and the sign of f just inside the box.
fn endpoint(diffs: &[Vec<Expansion>], upper: bool) -> Option<(u32, i8)> {
    for (j, d) in diffs.iter().enumerate() {
        let v = if upper { d.last() } else { d.first() }?;
        let s = sign(v);
        if s != 0 {
            let inside = if upper && j % 2 == 1 { -s } else { s };
            return Some((j as u32, inside));
        }
    }
    None
}
fn strict_order(diffs: &[Vec<Expansion>]) -> Option<usize> {
    diffs.iter().position(|d| {
        let s = sign(&d[0]);
        s != 0 && d.iter().all(|c| sign(c) == s)
    })
}

#[derive(Clone, Debug)]
pub(crate) struct CertifiedRoot {
    pub(crate) parameter: f64,
    pub(crate) parameter_interval: [f64; 2],
    pub(crate) multiplicity: u32,
}
pub(crate) enum SpanClass {
    Overlap,
    Roots(Vec<CertifiedRoot>),
}

/// Classify all roots of one span, returning the unresolved interval on failure. `boxes` is the shared work counter.
pub(crate) fn classify_span(
    span: &Curve,
    plane: Plane,
    domain: [f64; 2],
    options: Options,
    boxes: &mut usize,
) -> std::result::Result<SpanClass, [f64; 2]> {
    let Some(coefficients) = exact_coefficients(span, plane) else {
        return Err(domain);
    };
    if coefficients.iter().all(|c| sign(c) == 0) {
        return Ok(SpanClass::Overlap);
    }
    let map = |s: f64| domain[0] + (domain[1] - domain[0]) * s;
    let mut roots: Vec<CertifiedRoot> = Vec::new();
    let push = |roots: &mut Vec<CertifiedRoot>, s: f64, iv: [f64; 2], m: u32| {
        if !roots.iter().any(|r| r.parameter == map(s)) {
            roots.push(CertifiedRoot {
                parameter: map(s),
                parameter_interval: [map(iv[0]), map(iv[1])],
                multiplicity: m,
            });
        }
    };
    let mut pending = vec![(0f64, 1f64, coefficients, 0usize)];
    while let Some((lo, hi, c, depth)) = pending.pop() {
        if *boxes >= options.max_boxes {
            return Err([map(lo), map(hi)]);
        }
        *boxes += 1;
        let diffs = differences(&c);
        let Some(m) = strict_order(&diffs) else {
            // Identically zero on a sub-box means zero on the whole span.
            return Err([map(lo), map(hi)]);
        };
        let (Some((k_lo, s_lo)), Some((k_hi, s_hi))) =
            (endpoint(&diffs, false), endpoint(&diffs, true))
        else {
            return Err([map(lo), map(hi)]);
        };
        if k_lo > 0 {
            push(&mut roots, lo, [lo, lo], k_lo);
        }
        if k_hi > 0 {
            push(&mut roots, hi, [hi, hi], k_hi);
        }
        let Some(r) = (m as u32).checked_sub(k_lo + k_hi) else {
            return Err([map(lo), map(hi)]);
        };
        let odd = s_lo != s_hi;
        if r == 0 || (r == 1 && !odd) {
            continue;
        }
        if r == 1 {
            // Exactly one simple interior root: bisect on exact signs.
            let (mut a, mut b, mut cc, mut sa) = (lo, hi, c, s_lo);
            let mut refinement_depth = depth;
            loop {
                let mid = a + (b - a) * 0.5;
                if (map(b) - map(a)) <= options.parameter_tolerance || mid == a || mid == b {
                    push(&mut roots, mid, [a, b], 1);
                    break;
                }
                if *boxes >= options.max_boxes || refinement_depth >= options.max_depth {
                    return Err([map(a), map(b)]);
                }
                *boxes += 1;
                refinement_depth += 1;
                let Some((left, right)) = halve(&cc) else {
                    return Err([map(a), map(b)]);
                };
                let Some(midpoint) = left.last() else {
                    return Err([map(a), map(b)]);
                };
                let sm = sign(midpoint);
                if sm == 0 {
                    push(&mut roots, mid, [mid, mid], 1);
                    break;
                }
                if sm != sa {
                    (b, cc) = (mid, left);
                } else {
                    (a, cc, sa) = (mid, right, sm);
                }
            }
            continue;
        }
        let mid = lo + (hi - lo) * 0.5;
        if depth >= options.max_depth || mid == lo || mid == hi {
            return Err([map(lo), map(hi)]);
        }
        let Some((left, right)) = halve(&c) else {
            return Err([map(lo), map(hi)]);
        };
        pending.push((mid, hi, right, depth + 1));
        pending.push((lo, mid, left, depth + 1));
    }
    roots.sort_by(|a, b| a.parameter.total_cmp(&b.parameter));
    Ok(SpanClass::Roots(roots))
}

/// Isolate on the original B-spline, without rounding a knot insertion or
/// normalizing the coefficients of the authored plane. In particular an
/// isolated multiple root need not itself be representable in binary64.
fn original_contacts(
    curve: &Curve,
    source: Plane,
    plane: Plane,
    options: Options,
    boxes: &mut usize,
) -> Option<Report<CurvePlaneComponent>> {
    use nurbs_core::curve_plane::{self as original, Classification};

    let remaining = options.max_boxes.checked_sub(*boxes)?;
    if remaining == 0 {
        return None;
    }
    let proof = original::inspect_with_exact_budget(
        curve,
        source.normal,
        source.offset,
        options.parameter_tolerance,
        remaining,
        (remaining as u64 * 128).min(cad_predicates::MAX_WORK),
    )
    .ok()?;
    *boxes += proof.work;
    if !proof.coverage_resolved || *boxes > options.max_boxes {
        return None;
    }
    let mut report = Report {
        boxes_visited: *boxes,
        ..Report::default()
    };
    for cell in &proof.cells {
        if cell.classification != Classification::Coincident {
            continue;
        }
        if let Some(CurvePlaneComponent::Overlap {
            parameter_interval, ..
        }) = report.components.last_mut()
            && parameter_interval[1] == cell.domain[0]
        {
            parameter_interval[1] = cell.domain[1];
        } else {
            report.components.push(CurvePlaneComponent::Overlap {
                parameter_interval: cell.domain,
                control_residual: 0.,
            });
        }
    }
    let mut previous = None;
    for event in proof.root_events() {
        let [lo, hi] = event.parameter_bounds;
        let cell = &proof.cells[*event.cells.first()?];
        let multiplicity = u32::try_from(cell.root_multiplicity?).ok()?;
        if lo == hi && components_overlap_contains(&report.components, lo) {
            continue;
        }
        // A knot with different one-sided orders is a kink, not one smooth
        // contact. Neither overlapping isolators nor their midpoints are IDs.
        if event
            .cells
            .iter()
            .any(|&i| proof.cells[i].root_multiplicity != cell.root_multiplicity)
            || previous.is_some_and(|end| end >= lo)
            || hi - lo > options.parameter_tolerance
        {
            return None;
        }
        previous = Some(hi);
        let parameter = lo + (hi - lo) * 0.5;
        let point = point3(&curve.evaluate(parameter).ok()?.point);
        let residual = plane.distance(point).abs();
        if !residual.is_finite() || residual > options.distance_tolerance {
            return None;
        }
        let contact = if lo == hi && curve.domain().contains(&lo) {
            Contact::Boundary
        } else if multiplicity > 1 {
            Contact::Tangent { multiplicity }
        } else {
            Contact::Transverse
        };
        report
            .components
            .push(CurvePlaneComponent::Point(CurvePoint {
                parameter,
                parameter_interval: [lo, hi],
                point,
                plane_residual: residual,
                contact,
            }));
    }
    report.components.sort_by(|a, b| {
        let start = |c: &CurvePlaneComponent| match c {
            CurvePlaneComponent::Point(p) => p.parameter,
            CurvePlaneComponent::Overlap {
                parameter_interval, ..
            } => parameter_interval[0],
        };
        start(a).total_cmp(&start(b))
    });
    Some(report)
}

/// Re-run a curve/plane query whose subdivision report refused a tangency or
/// near-coincidence. Returns `None` when any span cannot be certified, so the
/// caller keeps the original typed refusal.
pub(crate) fn certify_tangencies(
    curve: &Curve,
    source: Plane,
    plane: Plane,
    options: Options,
    boxes_visited: usize,
) -> Result<Option<Report<CurvePlaneComponent>>> {
    let mut boxes = boxes_visited;
    if let Some(report) = original_contacts(curve, source, plane, options, &mut boxes) {
        return Ok(Some(report));
    }
    let domain = curve.domain();
    if curve.control_points.len() != curve.degree + 1
        || curve.knots[..=curve.degree].iter().any(|&k| k != domain[0])
        || curve.knots[curve.degree + 1..]
            .iter()
            .any(|&k| k != domain[1])
    {
        return Ok(None);
    }
    let mut report = Report::default();
    match classify_span(curve, source, domain, options, &mut boxes) {
        Err(_) => return Ok(None),
        Ok(SpanClass::Overlap) => report.components.push(CurvePlaneComponent::Overlap {
            parameter_interval: domain,
            control_residual: 0.,
        }),
        Ok(SpanClass::Roots(roots)) => {
            for root in roots {
                let point = point3(&curve.evaluate(root.parameter)?.point);
                let residual = plane.distance(point).abs();
                if !residual.is_finite() || residual > options.distance_tolerance {
                    return Ok(None);
                }
                let contact = if domain.contains(&root.parameter) {
                    Contact::Boundary
                } else if root.multiplicity > 1 {
                    Contact::Tangent {
                        multiplicity: root.multiplicity,
                    }
                } else {
                    Contact::Transverse
                };
                report
                    .components
                    .push(CurvePlaneComponent::Point(CurvePoint {
                        parameter: root.parameter,
                        parameter_interval: root.parameter_interval,
                        point,
                        plane_residual: residual,
                        contact,
                    }));
            }
        }
    }
    report.boxes_visited = boxes;
    Ok(Some(report))
}
fn components_overlap_contains(components: &[CurvePlaneComponent], t: f64) -> bool {
    components.iter().any(|c| {
        matches!(c, CurvePlaneComponent::Overlap { parameter_interval, .. }
            if parameter_interval[0] <= t && t <= parameter_interval[1])
    })
}
