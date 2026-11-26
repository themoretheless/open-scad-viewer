//! Exact port alignment for straight rims and source-clock spline restrictions.
use super::{Curve, Model, Result, edge_ports};
use crate::edge_partition::{PcurveCut, partition_to_vertex_and_uv};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;
use nurbs_core::curve_partition_agreement::{
    exact_bezier_span_partition, verify_exact_bspline_restriction,
};
use std::collections::{BTreeMap, BTreeSet};

fn line(curve: &Curve) -> bool {
    curve.degree == 1
        && !curve.periodic
        && curve.control_points.len() == 2
        && curve.weights[0] == curve.weights[1]
}

fn fraction(ends: [[f64; 3]; 2], point: [f64; 3]) -> Option<Q> {
    let [start, end] = ends;
    for axis in 0..3 {
        if point[axis] < start[axis].min(end[axis]) || point[axis] > start[axis].max(end[axis]) {
            return None;
        }
    }
    let axis = (0..3).find(|&axis| start[axis] != end[axis])?;
    if point[axis] == start[axis] || point[axis] == end[axis] {
        return None;
    }
    let [start, end, point] = [start, end, point].map(|p| p.map(|x| Q::from_float(x).unwrap()));
    let t = (&point[axis] - &start[axis]) / (&end[axis] - &start[axis]);
    (0..3)
        .all(|axis| &start[axis] + &t * (&end[axis] - &start[axis]) == point[axis])
        .then_some(t)
}

fn clock(curve: &Curve, t: &Q) -> Option<f64> {
    let [lo, hi] = curve.domain().map(|x| Q::from_float(x).unwrap());
    let value = &lo + t * (hi - &lo);
    representable(value)
}

fn representable(value: Q) -> Option<f64> {
    let stored = value.to_f64()?;
    (Q::from_float(stored)? == value).then_some(stored)
}

fn restriction_ports(
    original: &Curve,
    candidate: &Curve,
    ends: [[f64; 3]; 2],
    exact_work: &mut u64,
) -> Result<Option<[(Q, [f64; 3]); 2]>> {
    let [lo, hi] = original.domain();
    let [start, end] = candidate.domain();
    if candidate.periodic
        || !candidate.knots[..=candidate.degree]
            .iter()
            .all(|&knot| knot == start)
        || !candidate.knots[candidate.control_points.len()..]
            .iter()
            .all(|&knot| knot == end)
        || candidate.control_points[0].as_slice() != ends[0]
        || candidate.control_points.last().unwrap().as_slice() != ends[1]
    {
        return Ok(None);
    }
    // A positive-weight rational curve stays inside the hull of its poles.
    // Both ports of a restriction must lie within each coordinate bound.
    if original.weights.iter().all(|&w| w > 0.0)
        && (0..3).any(|axis| {
            let (lo, hi) = original.control_points.iter().fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(lo, hi), p| (lo.min(p[axis]), hi.max(p[axis])),
            );
            ends.iter().any(|p| p[axis] < lo || p[axis] > hi)
        })
    {
        return Ok(None);
    }
    let index = [lo, hi].map(|x| Q::from_float(x).unwrap());
    let mut intervals = vec![[start, end]];
    let affine_range = affine_source_range(original, ends);
    let mut need_root_search = affine_range.is_none();
    if let Some(source_range) = affine_range {
        if !intervals.contains(&source_range) {
            intervals.push(source_range);
        }
    } else if let Some(spans) = exact_bezier_span_partition(original)? {
        let mut endpoints = [BTreeSet::new(), BTreeSet::new()];
        let mut possible_interior = [false; 2];
        for span in spans {
            // Every Bernstein basis function is positive in the open span.
            // An extremal coordinate can occur there only on a constant axis.
            for (i, point) in ends.iter().enumerate() {
                possible_interior[i] |= (0..3).all(|axis| {
                    let coordinate = point[axis];
                    span.control_points.iter().all(|p| p[axis] == coordinate)
                        || (span.control_points.iter().any(|p| p[axis] < coordinate)
                            && span.control_points.iter().any(|p| p[axis] > coordinate))
                });
            }
            let points = [&span.control_points[0], span.control_points.last().unwrap()];
            for (parameter, point) in span.domain().into_iter().zip(points) {
                for (i, end) in ends.iter().enumerate() {
                    if point.as_slice() == end {
                        endpoints[i].insert(if parameter == 0. {
                            0
                        } else {
                            parameter.to_bits()
                        });
                    }
                }
            }
        }
        if (0..2).any(|i| endpoints[i].is_empty() && !possible_interior[i]) {
            return Ok(None);
        }
        need_root_search = possible_interior.into_iter().any(|possible| possible);
        let mut proposed = BTreeSet::from([[start, end].map(f64::to_bits)]);
        for &first in &endpoints[0] {
            for &last in &endpoints[1] {
                *exact_work = exact_work.checked_sub(1).ok_or_else(|| {
                    crate::Error::new(
                        "BREP_RESOURCE_LIMIT",
                        "Rim knot pairs exceeded their work budget",
                    )
                })?;
                let mut interval = [first, last].map(f64::from_bits);
                interval.sort_by(f64::total_cmp);
                if interval[0] < interval[1]
                    && interval != [lo, hi]
                    && proposed.insert(interval.map(f64::to_bits))
                {
                    intervals.push(interval);
                }
            }
        }
    }
    if need_root_search {
        let monotone = monotone_source_range(original, ends, exact_work)?;
        if let Some(range) = monotone {
            if !intervals.contains(&range) {
                intervals.push(range);
            }
        } else if let Some(first) = spatial_port_candidates(original, ends[0], exact_work)?
            && let Some(last) = spatial_port_candidates(original, ends[1], exact_work)?
        {
            for a in first {
                for &b in &last {
                    *exact_work = exact_work.checked_sub(1).ok_or_else(rim_root_budget)?;
                    let mut range = [a, b];
                    range.sort_by(f64::total_cmp);
                    if range[0] < range[1] && !intervals.contains(&range) {
                        intervals.push(range);
                    }
                }
            }
        }
    }
    let mut matched = None;
    for [start, end] in intervals {
        if start < lo || end > hi || [start, end] == [lo, hi] {
            continue;
        }
        let clock =
            [start, end].map(|t| (Q::from_float(t).unwrap() - &index[0]) / (&index[1] - &index[0]));
        for reversed in [false, true] {
            let Some(candidate) = super::reclock_curve(candidate, [start, end], reversed) else {
                continue;
            };
            if !restriction_equal(original, &candidate, exact_work)? {
                continue;
            }
            let ports =
                std::array::from_fn(|i| (clock[i].clone(), ends[i ^ usize::from(reversed)]));
            if matched.replace(ports).is_some() {
                return Ok(None);
            }
        }
    }
    Ok(matched)
}

fn rim_root_budget() -> crate::Error {
    crate::Error::new("BREP_RESOURCE_LIMIT", "Spline rim roots exceeded their work budget")
}

// A coordinate-plane census proposes source parameters even when no
// monotone projection exists. The spatial restriction predicate checks them.
fn spatial_port_candidates(
    curve: &Curve,
    point: [f64; 3],
    work: &mut u64,
) -> Result<Option<Vec<f64>>> {
    use cad_predicates::{
        AuthoredScalar, Limits, OriginalPlaneRootsOutcome, PredicateContext, Reason, SourceArena,
        ToleranceContext, rational_bspline_plane_roots,
    };
    let n = curve.control_points.len();
    if n > 256 || !(1..=25).contains(&curve.degree) {
        return Ok(None);
    }
    let mut values: Vec<_> = curve.control_points.iter().zip(&curve.weights)
        .flat_map(|(p, &w)| [p[0], p[1], p[2], w]).collect();
    values.extend(&curve.knots);
    let plane_start = values.len();
    for (axis, coordinate) in point.into_iter().enumerate() {
        let mut plane = [0.; 4];
        plane[axis] = 1.;
        plane[3] = coordinate;
        values.extend(plane);
    }
    let arena = SourceArena::authored(
        "brep-core/rim-port", 1,
        values.into_iter().map(|v| AuthoredScalar::Binary64Bits(v.to_bits())).collect(),
    ).map_err(|_| crate::invalid("Invalid spline rim source"))?;
    let controls: Vec<_> = (0..n)
        .map(|i| std::array::from_fn(|j| arena.leaf(4 * i + j).unwrap())).collect();
    let knots: Vec<_> = (0..curve.knots.len()).map(|i| arena.leaf(4 * n + i).unwrap()).collect();
    let mut roots = BTreeSet::new();
    for span in curve.degree..n {
        let [lo, hi] = [curve.knots[span], curve.knots[span + 1]];
        if lo == hi {
            continue;
        }
        let active = &curve.control_points[span - curve.degree..=span];
        if (0..3).any(|axis| active.iter().all(|p| p[axis] < point[axis])
            || active.iter().all(|p| p[axis] > point[axis]))
        {
            continue;
        }
        let mut found = false;
        for axis in 0..3 {
            *work = work.checked_sub(1).ok_or_else(rim_root_budget)?;
            if *work == 0 {
                return Err(rim_root_budget());
            }
            let plane = std::array::from_fn(|j| arena.leaf(plane_start + 4 * axis + j).unwrap());
            let tolerance = ToleranceContext::default_valid();
            let mut context = PredicateContext::new(&arena, &tolerance, Limits {
                max_work: *work, ..Limits::default()
            }, None);
            let decision = rational_bspline_plane_roots(
                &mut context, &controls, &knots, curve.degree, span, plane, f64::EPSILON,
            ).map_err(|_| crate::invalid("Invalid spline rim root query"))?;
            *work -= decision.work_used;
            match decision.outcome {
                OriginalPlaneRootsOutcome::Coincident => continue,
                OriginalPlaneRootsOutcome::Indeterminate(Reason::ResourceLimit) => return Err(rim_root_budget()),
                OriginalPlaneRootsOutcome::Indeterminate(_) => return Ok(None),
                OriginalPlaneRootsOutcome::Roots(events) => {
                    found = true;
                    let [a, b] = [lo, hi].map(|t| Q::from_float(t).unwrap());
                    for event in events {
                        let [s, t] = event.interval;
                        for u in [s, s.midpoint(t), t] {
                            let q = &a + Q::from_float(u).unwrap() * (&b - &a);
                            if let Some(parameter) = q.to_f64() {
                                // The normalized root and its mapped clock
                                // each round to binary64. Check adjacent
                                // clocks too, with no tolerance in acceptance.
                                for candidate in [parameter.next_down(), parameter, parameter.next_up()] {
                                    if lo <= candidate && candidate <= hi {
                                        roots.insert(if candidate == 0. { 0 } else { candidate.to_bits() });
                                    }
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }
        if !found {
            return Ok(None);
        }
    }
    Ok(Some(roots.into_iter().map(f64::from_bits).collect()))
}

// Inversion proposes a source interval. The exact restriction check still
// verifies the full spatial curve and both oriented endpoints.
fn monotone_source_range(
    original: &Curve,
    ends: [[f64; 3]; 2],
    exact_work: &mut u64,
) -> Result<Option<[f64; 2]>> {
    use nurbs_core::point_inversion::{PointInversionOptions, invert_point};
    let [lo, hi] = original.domain();
    let points = &original.control_points;
    if original.periodic
        || original.knots[..=original.degree].iter().any(|&k| k != lo)
        || original.knots[points.len()..].iter().any(|&k| k != hi)
        || ends.iter().any(|point| (0..3).any(|axis| {
            points.iter().all(|control| control[axis] > point[axis])
                || points.iter().all(|control| control[axis] < point[axis])
        }))
    {
        return Ok(None);
    }
    *exact_work = exact_work.checked_sub(256 + 3 * points.len() as u64).ok_or_else(|| {
        crate::Error::new("BREP_RESOURCE_LIMIT", "Spline rim inversion exceeded its work budget")
    })?;
    if !has_monotone_projection(points) {
        return Ok(None);
    }
    let mut range = [lo, hi];
    for (parameter, point) in range.iter_mut().zip(ends) {
        let Ok(result) = invert_point(original, &point, PointInversionOptions::default()) else {
            return Ok(None);
        };
        if !result.converged {
            return Ok(None);
        }
        *parameter = result.parameter;
    }
    range.sort_by(f64::total_cmp);
    Ok((range[0] < range[1]).then_some(range))
}

fn has_monotone_projection(points: &[Vec<f64>]) -> bool {
    if (0..3).any(|axis| {
        points.windows(2).all(|pair| pair[0][axis] < pair[1][axis])
            || points.windows(2).all(|pair| pair[0][axis] > pair[1][axis])
    }) {
        return true;
    }
    // Strict ordering of the projected controls implies strict ordering
    // along the positive-weight spline. Compare the chord projections
    // exactly to avoid accepting a rounded sign.
    let exact = |point: &[f64]| -> [Q; 3] {
        std::array::from_fn(|axis| Q::from_float(point[axis]).unwrap())
    };
    let start = exact(&points[0]);
    let end = exact(points.last().unwrap());
    let chord: [Q; 3] = std::array::from_fn(|axis| &end[axis] - &start[axis]);
    let project = |point: &[f64]| -> Q {
        exact(point).iter().zip(&chord).map(|(p, d)| p * d).sum()
    };
    let mut previous = project(&points[0]);
    for point in &points[1..] {
        let next = project(point);
        if next <= previous {
            return false;
        }
        previous = next;
    }
    true
}

/// An exact affine world coordinate gives a source interval from the target
/// ports. The entire spline still has to pass the restriction predicate.
fn affine_source_range(original: &Curve, ends: [[f64; 3]; 2]) -> Option<[f64; 2]> {
    let [lo, hi] = original.domain();
    let degree = original.degree;
    if original.control_points.len() != degree + 1
        || original.weights.iter().any(|&w| w != original.weights[0])
        || original.knots[..=degree].iter().any(|&k| k != lo)
        || original.knots[degree + 1..].iter().any(|&k| k != hi)
    {
        return None;
    }
    let scalar =
        |index: usize, axis: usize| Q::from_float(original.control_points[index][axis]).unwrap();
    let order = Q::from_integer(degree.into());
    for axis in 0..3 {
        let start = scalar(0, axis);
        let step = scalar(degree, axis) - &start;
        if step == Q::from_integer(0.into())
            || (0..=degree)
                .any(|i| (scalar(i, axis) - &start) * &order != &step * Q::from_integer(i.into()))
        {
            continue;
        }
        let fraction = |point: [f64; 3]| (Q::from_float(point[axis]).unwrap() - &start) / &step;
        let mut domain = [
            clock(original, &fraction(ends[0]))?,
            clock(original, &fraction(ends[1]))?,
        ];
        domain.sort_by(f64::total_cmp);
        return (domain[0] < domain[1]).then_some(domain);
    }
    None
}

fn restriction_equal(original: &Curve, child: &Curve, exact_work: &mut u64) -> Result<bool> {
    if *exact_work == 0 {
        return Err(crate::Error::new(
            "BREP_RESOURCE_LIMIT",
            "Spline rim restriction exceeded its exact work budget",
        ));
    }
    let Some(proof) = verify_exact_bspline_restriction(original, child, *exact_work)? else {
        return Ok(false);
    };
    *exact_work -= proof.work_used;
    Ok(proof.outcome == cad_predicates::BezierIdentity::Equal)
}

fn uv_point(curve: &Curve, parameter: f64) -> Result<Option<[f64; 2]>> {
    let [lo, hi] = curve.domain();
    let Some(start) = curve.knots.windows(2).find_map(|span| {
        (span[0] >= lo && span[1] <= hi && span[0] < parameter && parameter <= span[1])
            .then_some(span[0])
    }) else {
        return Ok(None);
    };
    let a = Q::from_float(start).unwrap();
    let b = Q::from_float(parameter).unwrap();
    let net = crate::profile_certificate::exact_curve_bernstein_interval(curve, &a, &b)?;
    let [x, y, w] = net.last().unwrap();
    Ok(representable(x / w)
        .zip(representable(y / w))
        .map(|(u, v)| [u, v]))
}

// A proposal only: moving exterior knots can change the basis. Callers
// must prove identity on the whole period before replacing the original.
fn clamped_period(curve: &Curve) -> Option<Curve> {
    let mut active = super::open_active_basis(curve);
    let [lo, hi] = curve.domain();
    if active.domain() != [lo, hi] {
        return None;
    }
    active.knots[..active.degree].fill(lo);
    active.knots[active.control_points.len()..].fill(hi);
    Some(active)
}

// The clamped source has already been proved identical over the original
// period. Restrict each tile separately before carrying its clock across the seam.
fn restrict_across_period(
    source: &Curve,
    [start, end]: [f64; 2],
    work: &mut u64,
) -> Result<Option<Curve>> {
    let [lo, hi] = source.domain();
    let q = |value| Q::from_float(value).unwrap();
    if !(lo <= start && start < hi && hi < end) || q(end) - q(start) > q(hi) - q(lo) {
        return Ok(None);
    }
    let Some(tail_end) = representable(q(end) - q(hi) + q(lo)) else {
        return Ok(None);
    };
    let mut head = source.trim(start, hi)?;
    let tail = source.trim(lo, tail_end)?;
    if !restriction_equal(source, &head, work)?
        || !restriction_equal(source, &tail, work)?
        || head.control_points.last() != tail.control_points.first()
    {
        return Ok(None);
    }
    let Some(tail) = super::reclock_curve(&tail, [hi, end], false) else {
        return Ok(None);
    };
    let scale = q(*head.weights.last().unwrap()) / q(tail.weights[0]);
    let Some(weights) = tail
        .weights
        .iter()
        .skip(1)
        .map(|&weight| representable(q(weight) * &scale))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(None);
    };
    head.knots.pop();
    head.knots.extend_from_slice(&tail.knots[head.degree + 1..]);
    head.control_points
        .extend(tail.control_points.into_iter().skip(1));
    head.weights.extend(weights);
    head.validate()?;
    Ok(Some(head))
}

fn directed_restriction(
    original: &Curve,
    [first, last]: [f64; 2],
    work: &mut u64,
) -> Result<Option<Curve>> {
    original.validate()?;
    let reversed = first > last;
    let interval @ [start, end] = if reversed {
        [last, first]
    } else {
        [first, last]
    };
    let [lo, hi] = original.domain();
    if start >= end {
        return Ok(None);
    }
    let native @ [start, end] = if original.periodic {
        let q = |value| Q::from_float(value).unwrap();
        let period = q(hi) - q(lo);
        let shift = ((q(start) - q(lo)) / &period).floor() * period;
        let Some(native) = interval
            .map(|t| representable(q(t) - &shift))
            .into_iter()
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        [native[0], native[1]]
    } else if lo <= start && end <= hi {
        interval
    } else {
        return Ok(None);
    };
    let basis;
    let source = if original.periodic {
        let Some(opened) = clamped_period(original) else {
            return Ok(None);
        };
        if !super::same_curve(original, &opened, false, work)? {
            return Ok(None);
        }
        basis = opened;
        &basis
    } else {
        original
    };
    let restricted = if end > hi {
        let Some(restricted) = restrict_across_period(source, native, work)? else {
            return Ok(None);
        };
        restricted
    } else {
        let restricted = source.trim(start, end)?;
        if restricted.domain() != native || !restriction_equal(source, &restricted, work)? {
            return Ok(None);
        }
        restricted
    };
    if reversed || native != interval {
        Ok(super::reclock_curve(&restricted, interval, reversed))
    } else {
        Ok(Some(restricted))
    }
}

/// Materialize explicitly trimmed rims before revalidating their vertices
/// and face lifts. The original window must have an exact representation.
pub(super) fn restrict_authored_rims(patches: &[Model]) -> Result<Option<Vec<Model>>> {
    let mut result = patches.to_vec();
    let mut changed = false;
    let mut work = cad_predicates::MAX_WORK;
    for patch in &mut result {
        patch.0.validate_topology()?;
        let rims: BTreeSet<_> = brep_topology::explorer::boundary_edges(&patch.0)
            .into_iter()
            .collect();
        for wire in 0..patch.loops.len() {
            for coedge in 0..patch.loops[wire].coedges.len() {
                let use_ = &patch.loops[wire].coedges[coedge];
                let Some(mut trim) = use_.trim().filter(|_| rims.contains(&use_.edge)) else {
                    continue;
                };
                let edge = use_.edge;
                let original = &patch.edges[edge].curve;
                original.validate()?;
                let spatial = if trim.curve_parameter != original.domain() {
                    let Some(curve) =
                        directed_restriction(original, trim.curve_parameter, &mut work)?
                    else {
                        continue;
                    };
                    let ends = edge_ports(patch, edge);
                    if curve.control_points[0].as_slice() != ends[0]
                        || curve.control_points.last().unwrap().as_slice() != ends[1]
                    {
                        continue;
                    }
                    trim.curve_parameter = curve.domain();
                    Some(curve)
                } else {
                    None
                };
                use_.pcurve.validate()?;
                let uv_domain = use_.pcurve.domain();
                let uv = if use_.pcurve.periodic
                    && trim
                        .pcurve_parameter
                        .iter()
                        .any(|&t| t < uv_domain[0] || t > uv_domain[1])
                {
                    let Some(curve) =
                        directed_restriction(&use_.pcurve, trim.pcurve_parameter, &mut work)?
                    else {
                        continue;
                    };
                    trim.pcurve_parameter = curve.domain();
                    Some(curve)
                } else {
                    None
                };
                if spatial.is_none() && uv.is_none() {
                    continue;
                }
                let use_ = &mut patch.0.loops[wire].coedges[coedge];
                if let Some(curve) = spatial {
                    patch.0.edges[edge].curve = curve;
                }
                if let Some(curve) = uv {
                    use_.pcurve = curve;
                }
                *use_ = use_.clone().with_trim(trim)?;
                changed = true;
            }
        }
    }
    Ok(changed.then_some(result))
}

pub(super) fn refine(patches: &[&Model], max_pairs: usize) -> Result<Option<Vec<Model>>> {
    let rims: Vec<_> = patches
        .iter()
        .map(|patch| brep_topology::explorer::boundary_edges(&patch.0))
        .collect();
    // Index both ports on each axis. A straight rim can be cut by either
    // port; a spline restriction requires both. Query the narrowest slab.
    let mut ports: [Vec<(f64, usize, usize)>; 3] = Default::default();
    for (slot, boundary) in rims.iter().enumerate() {
        for &edge in boundary {
            for p in edge_ports(patches[slot], edge) {
                for axis in 0..3 {
                    ports[axis].push((p[axis], slot, edge));
                }
            }
        }
    }
    for axis in &mut ports {
        axis.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut remaining = max_pairs;
    let mut exact_work = cad_predicates::MAX_WORK;
    let mut output: Vec<_> = patches.iter().map(|patch| (*patch).clone()).collect();
    let mut changed = false;
    for (slot, boundary) in rims.iter().enumerate() {
        let patch = &mut output[slot];
        for &edge in boundary {
            let original = &patch.edges[edge].curve;
            let opened = if original.periodic {
                let Some(clamped) = clamped_period(original) else {
                    continue;
                };
                Some(clamped)
            } else {
                None
            };
            let original = opened.as_ref().unwrap_or(original);
            let ends = edge_ports(patch, edge);
            let straight = line(original)
                && original
                    .control_points
                    .iter()
                    .zip(ends)
                    .all(|(a, b)| a.as_slice() == b);
            let mut cuts = BTreeMap::new();
            let candidates = (0..3).map(|axis| {
                let (lo, hi) = original.control_points.iter().fold(
                    (f64::INFINITY, f64::NEG_INFINITY),
                    |(lo, hi), p| (lo.min(p[axis]), hi.max(p[axis])),
                );
                let index = &ports[axis];
                let start = index.partition_point(|entry| entry.0 < lo);
                let end = index.partition_point(|entry| entry.0 <= hi);
                &index[start..end]
            }).min_by_key(|slice| slice.len()).unwrap();
            let pairs: BTreeSet<_> = candidates.iter()
                .map(|&(_, other, edge)| (other, edge))
                .filter(|&(other, _)| other != slot)
                .collect();
            for (other, other_edge) in pairs {
                    let candidate = &patches[other].edges[other_edge].curve;
                    if !straight && candidate.periodic {
                        continue;
                    }
                    remaining = remaining.checked_sub(1).ok_or_else(|| {
                        crate::Error::new(
                            "BREP_RESOURCE_LIMIT",
                            "Rim alignment exceeded its pair budget",
                        )
                    })?;
                    let endpoints = edge_ports(patches[other], other_edge);
                    if straight {
                        for point in endpoints {
                            if let Some(t) = fraction(ends, point) {
                                cuts.insert(t, point);
                            }
                        }
                    } else if let Some(ports) =
                        restriction_ports(original, candidate, endpoints, &mut exact_work)?
                    {
                        for (t, point) in ports {
                            if t > Q::from_integer(0.into()) && t < Q::from_integer(1.into()) {
                                cuts.insert(t, point);
                            }
                        }
                    }
            }
            let mut active = edge;
            // Keep the source clock even after each child has a shorter range.
            let Some(cuts) = cuts
                .into_iter()
                .map(|(t, point)| clock(original, &t).map(|parameter| (parameter, point)))
                .collect::<Option<Vec<_>>>()
            else {
                return Ok(None);
            };
            if !cuts.is_empty()
                && let Some(opened) = opened
            {
                if !super::same_curve(&patch.edges[edge].curve, &opened, false, &mut exact_work)? {
                    continue;
                }
                patch.edges[edge].curve = opened;
                patch.rebuild_topology_ids();
            }
            for (parameter, point) in cuts {
                let Some((wire, coedge, use_)) =
                    patch.loops.iter().enumerate().find_map(|(wire, loop_)| {
                        loop_
                            .coedges
                            .iter()
                            .enumerate()
                            .find(|(_, use_)| use_.edge == active)
                            .map(|(coedge, use_)| (wire, coedge, use_))
                    })
                else {
                    return Ok(None);
                };
                let curve = &patch.edges[active].curve;
                let mut trim = use_.trim();
                if trim.is_some_and(|trim| trim.curve_parameter != curve.domain()) {
                    return Ok(None);
                }
                let mut prepared_uv = if use_.pcurve.periodic {
                    let Some(clamped) = clamped_period(&use_.pcurve) else {
                        return Ok(None);
                    };
                    if !super::same_curve(&use_.pcurve, &clamped, false, &mut exact_work)? {
                        return Ok(None);
                    }
                    Some(clamped)
                } else {
                    None
                };
                let pcurve = prepared_uv.as_ref().unwrap_or(&use_.pcurve);
                if let Some(trim) = &mut trim
                    && trim.pcurve_parameter != pcurve.domain()
                {
                    let [start, end] = trim.pcurve_parameter;
                    let reversed = start > end;
                    let [lo, hi] = if reversed { [end, start] } else { [start, end] };
                    let [a, b] = pcurve.domain();
                    if !(a <= lo && lo < hi && hi <= b) {
                        return Ok(None);
                    }
                    let restricted = match crate::profile::pcurve_trim::restrict_continuous_pcurve(
                        pcurve,
                        [lo, hi],
                    ) {
                        Ok(restricted) => restricted,
                        Err(error) if error.code == "BREP_UNSUPPORTED_OPERATION" => {
                            pcurve.trim(lo, hi)?
                        }
                        Err(error) => return Err(error),
                    };
                    if restricted.domain() != [lo, hi]
                        || !restriction_equal(pcurve, &restricted, &mut exact_work)?
                    {
                        return Ok(None);
                    }
                    prepared_uv = if reversed {
                        let Some(reversed) = super::reclock_curve(&restricted, [lo, hi], true)
                        else {
                            return Ok(None);
                        };
                        Some(reversed)
                    } else {
                        Some(restricted)
                    };
                    // UV endpoint ownership follows the directed traversal,
                    // which the reflected basis preserves.
                    trim.pcurve_parameter = [lo, hi];
                }
                let pcurve = prepared_uv.as_ref().unwrap_or(&use_.pcurve);
                let [lo, hi] = curve.domain().map(|x| Q::from_float(x).unwrap());
                let t = (Q::from_float(parameter).unwrap() - &lo) / (hi - &lo);
                let uv_fraction = if use_.reversed {
                    Q::from_integer(1.into()) - t
                } else {
                    t
                };
                let Some(uv) = clock(pcurve, &uv_fraction) else {
                    return Ok(None);
                };
                let Some(uv_vertex) = uv_point(pcurve, uv)? else {
                    return Ok(None);
                };
                if let Some(pcurve) = prepared_uv {
                    let use_ = &mut patch.loops[wire].coedges[coedge];
                    use_.pcurve = pcurve;
                    if let Some(trim) = trim {
                        *use_ = use_.clone().with_trim(trim)?;
                    }
                    patch.rebuild_topology_ids();
                }
                let part = partition_to_vertex_and_uv(
                    patch,
                    active,
                    parameter,
                    &[PcurveCut {
                        wire,
                        coedge,
                        parameter: uv,
                    }],
                    point,
                    &[uv_vertex],
                    1000,
                )?;
                *patch = part.model;
                active = part.child_edges[1];
                changed = true;
            }
        }
    }
    Ok(changed.then_some(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_restriction_recovers_an_interior_port_through_an_oblique_projection() {
        let original = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![2., -1., 0.], vec![1., 1., 0.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let child = original.trim(0.5, 1.).unwrap();
        let original = original.insert(0.25, 1).unwrap();
        let child = super::super::reclock_curve(&child, [2., 4.], true).unwrap();
        let ends = [[1., 1., 0.], [1.25, -0.25, 0.]];
        let mut work = cad_predicates::MAX_WORK;
        let ports = restriction_ports(&original, &child, ends, &mut work).unwrap().unwrap();
        assert_eq!(ports, [
            (Q::new(1.into(), 2.into()), ends[1]),
            (Q::from_integer(1.into()), ends[0]),
        ]);
    }

    #[test]
    fn nonmonotone_restriction_recovers_a_port_from_coordinate_plane_roots() {
        let original = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![3., -0.5, 0.], vec![1., 1., 0.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let child = original.trim(0.5, 1.).unwrap();
        let original = original.insert(0.25, 1).unwrap();
        assert!(!has_monotone_projection(&original.control_points));
        let child = super::super::reclock_curve(&child, [2., 4.], true).unwrap();
        let ends = [[1., 1., 0.], [1.75, 0., 0.]];
        let mut work = cad_predicates::MAX_WORK;
        let candidates = spatial_port_candidates(&original, ends[1], &mut work).unwrap();
        assert!(candidates.as_ref().is_some_and(|values| values.contains(&0.5)), "{candidates:?}");
        let ports = restriction_ports(&original, &child, ends, &mut work).unwrap().unwrap();
        assert_eq!(ports, [
            (Q::new(1.into(), 2.into()), ends[1]),
            (Q::from_integer(1.into()), ends[0]),
        ]);
    }
}
