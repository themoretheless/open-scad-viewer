//! Spatial curve to UV: numerical proposals with full-interval lift admission.
use crate::{
    Result, check,
    curve::Curve,
    curve_surface_agreement::{self, Report as Agreement, Status},
    practical_operations::interpolate_curve_with_end_tangents,
    surface::Surface,
};
mod hermite;
mod projected_graph;
mod settle;
pub use settle::{settle_between, settle_point};
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub tolerance: f64,
    pub max_segments: usize,
    pub max_iterations: usize,
    pub agreement_cells: usize,
}
#[derive(Clone, Debug)]
pub struct Report {
    pub pcurve: Option<Curve>,
    pub agreement: Option<Agreement>,
    pub agreement_cells: usize,
    pub evaluations: usize,
    pub within_tolerance: bool,
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn sub(a: &[f64], b: &[f64]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn invert(a: [f64; 3], b: [f64; 3], d: [f64; 3]) -> Option<[f64; 2]> {
    let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
    let det = aa * bb - ab * ab;
    if !det.is_finite() || det <= 1e-18 * aa * bb || det <= 0. {
        return None;
    }
    let p = [
        (bb * dot(a, d) - ab * dot(b, d)) / det,
        (aa * dot(b, d) - ab * dot(a, d)) / det,
    ];
    p.iter().all(|x| x.is_finite()).then_some(p)
}
/// Axis whose chart derivative vanishes at this parameter (a pole or cone
/// apex). The remaining coordinate is geometrically free there and must follow
/// the adjacent sample for a continuous UV lift.
fn singular_chart_axis(s: &Surface, uv: &[f64]) -> Option<usize> {
    let e = s.evaluate_across_seam(uv[0], uv[1]).ok()?;
    let (du, dv) = e.first_derivatives()?;
    let (aa, bb) = (dot(du, du), dot(dv, dv));
    let large = aa.max(bb);
    if !large.is_finite() || large <= 0. {
        return Some(0);
    }
    if aa.min(bb) > 1e-12 * large {
        return None;
    }
    Some(if aa < bb { 0 } else { 1 })
}

fn domains(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
}
fn affine_candidate(c: &Curve, s: &Surface) -> Option<Curve> {
    if s.degree_u != 1
        || s.degree_v != 1
        || s.control_points.len() != 2
        || s.control_points[0].len() != 2
        || s.periodic_u
        || s.periodic_v
        || s.weights.iter().flatten().any(|w| *w != s.weights[0][0])
    {
        return None;
    }
    let o = &s.control_points[0][0];
    let a = sub(&s.control_points[1][0], o);
    let b = sub(&s.control_points[0][1], o);
    let domain = domains(s);
    let mut p = c.clone();
    p.control_points = c
        .control_points
        .iter()
        .map(|x| {
            let uv = invert(a, b, sub(x, o))?;
            Some(
                (0..2)
                    .map(|k| domain[k][0] + uv[k] * (domain[k][1] - domain[k][0]))
                    .collect(),
            )
        })
        .collect::<Option<Vec<_>>>()?;
    Some(p)
}

/// Closed charts repeat the same geometric boundary row twice; a parameter one
/// period away therefore denotes the same location and must not be clamped.
fn chart_periods(s: &Surface, domains: [[f64; 2]; 2]) -> [Option<f64>; 2] {
    [
        (s.periodic_u || s.closed_u()).then_some(domains[0][1] - domains[0][0]),
        (s.periodic_v || s.closed_v()).then_some(domains[1][1] - domains[1][0]),
    ]
}

/// One bounded Newton projection of a source point, returning an unwrapped
/// chart coordinate.  A seed on an interior knot has no derivatives; the
/// evaluation there is nudged into an adjacent span instead of abandoning the
/// sample.
fn project_point(
    s: &Surface,
    point: &[f64],
    seed: &mut [f64; 2],
    domains: [[f64; 2]; 2],
    periods: [Option<f64>; 2],
    iterations: usize,
    evaluations: &mut usize,
) -> Result<[f64; 2]> {
    let spans = [domains[0][1] - domains[0][0], domains[1][1] - domains[1][0]];
    for _ in 0..iterations {
        let mut e = s.evaluate_across_seam(seed[0], seed[1])?;
        *evaluations += 1;
        if e.first_derivatives().is_none() {
            // A sample can sit on two interior knots at once (a torus corner
            // in parameter space); only a diagonal nudge leaves both knots.
            let mut offsets = Vec::new();
            for du in [0., 1., -1.] {
                for dv in [0., 1., -1.] {
                    if du != 0. || dv != 0. {
                        offsets.push([du, dv]);
                    }
                }
            }
            'recover: for offset in offsets {
                let mut probe = *seed;
                for axis in 0..2 {
                    if offset[axis] == 0. {
                        continue;
                    }
                    probe[axis] = seed[axis] + offset[axis] * spans[axis] * 1e-9;
                    if periods[axis].is_none() {
                        probe[axis] = probe[axis].clamp(domains[axis][0], domains[axis][1]);
                    }
                }
                if probe == *seed {
                    continue;
                }
                let candidate = s.evaluate_across_seam(probe[0], probe[1])?;
                *evaluations += 1;
                if candidate.first_derivatives().is_some() {
                    e = candidate;
                    break 'recover;
                }
            }
        }
        let Some((du, dv)) = e.first_derivatives() else {
            break;
        };
        let residual = sub(point, &e.point);
        // Newton doubles digits per step; once the lift is at machine
        // precision, further iterations cannot improve the sample and only
        // repeat full surface jets.
        let point_sq = point.iter().map(|value| value * value).sum::<f64>().max(1.);
        if dot(residual, residual) <= 1e-28 * point_sq {
            break;
        }
        // At a cone apex or sphere pole one chart derivative vanishes: the
        // residual still lies along the surviving generator derivative, so
        // move along that direction instead of dividing by a near-zero column.
        let (aa, bb) = (dot(du, du), dot(dv, dv));
        let step = if aa <= 1e-12 * bb && bb > 1e-24 {
            Some([0., dot(dv, residual) / bb])
        } else if bb <= 1e-12 * aa && aa > 1e-24 {
            Some([dot(du, residual) / aa, 0.])
        } else {
            invert(du, dv, residual)
        };
        let Some(step) = step else {
            break;
        };
        let next = std::array::from_fn(|k| {
            let value = seed[k] + step[k];
            match periods[k] {
                Some(_) => value,
                None => value.clamp(domains[k][0], domains[k][1]),
            }
        });
        if next == *seed {
            break;
        }
        *seed = next;
    }
    // The knot-recovery evaluation is nudged slightly off the knot, which
    // biases a converged sample by that nudge. Snap a coordinate that is
    // within the bias of an authored knot back onto it when that improves the
    // actual lift.
    for axis in 0..2 {
        let Some(period) = periods[axis] else {
            continue;
        };
        let (knots, degree, count) = if axis == 0 {
            (&s.knots_u, s.degree_u, s.control_points.len())
        } else {
            (&s.knots_v, s.degree_v, s.control_points[0].len())
        };
        if knots.len() <= count || count <= degree {
            continue;
        }
        let tolerance = spans[axis] * 1e-8;
        let mut best = None;
        for &knot in &knots[degree..=count] {
            let candidate = knot + ((seed[axis] - knot) / period).round() * period;
            if (candidate - seed[axis]).abs() <= tolerance {
                best = Some(candidate);
            }
        }
        let Some(candidate) = best else { continue };
        let current = *seed;
        let mut snapped = current;
        snapped[axis] = candidate;
        let lifted = s.evaluate_across_seam(snapped[0], snapped[1])?.point;
        let error = sub(point, &lifted)
            .iter()
            .map(|value| value * value)
            .sum::<f64>();
        let prior = s.evaluate_across_seam(current[0], current[1])?.point;
        let prior_error = sub(point, &prior)
            .iter()
            .map(|value| value * value)
            .sum::<f64>();
        if error <= prior_error {
            *seed = snapped;
        }
    }
    Ok(*seed)
}

/// Sample the source curve on its own clock and pull every sample back to the
/// chart.  Closed axes are unwrapped and the whole traversal is shifted by
/// whole periods, which preserves every lift.
fn sample_source(
    c: &Curve,
    s: &Surface,
    segments: usize,
    limits: Limits,
    evaluations: &mut usize,
) -> Result<(Vec<f64>, Vec<Vec<f64>>)> {
    let [a, b] = c.domain();
    let parameters: Vec<f64> = (0..=segments)
        .map(|index| {
            if index == segments {
                b
            } else {
                a + (b - a) * index as f64 / segments as f64
            }
        })
        .collect();
    let uv = sample_parameters(c, s, &parameters, limits, evaluations)?;
    Ok((parameters, uv))
}

/// Project a prescribed increasing list of source parameters, choosing the
/// first seed by residual and carrying the converged seed across the list.
/// Closed axes are unwrapped and shifted by whole periods as one traversal.
fn sample_parameters(
    c: &Curve,
    s: &Surface,
    parameters: &[f64],
    limits: Limits,
    evaluations: &mut usize,
) -> Result<Vec<Vec<f64>>> {
    check(
        !parameters.is_empty(),
        "Pullback sampling needs at least one parameter",
    )?;
    let domains = domains(s);
    let periods = chart_periods(s, domains);
    let starts = |axis: usize| -> Vec<f64> {
        if periods[axis].is_none() {
            return vec![(domains[axis][0] + domains[axis][1]) * 0.5];
        }
        let (knots, degree, count) = if axis == 0 {
            (&s.knots_u, s.degree_u, s.control_points.len())
        } else {
            (&s.knots_v, s.degree_v, s.control_points[0].len())
        };
        let mut values: Vec<f64> = Vec::new();
        for &knot in &knots[degree..=count] {
            if knot >= domains[axis][0]
                && knot <= domains[axis][1]
                && values.last().is_none_or(|last| *last != knot)
            {
                values.push(knot);
            }
        }
        if values.is_empty() {
            values.push(domains[axis][0]);
        }
        if values.len() > 6 {
            let stride = values.len() as f64 / 6.;
            values = (0..6)
                .map(|i| values[(i as f64 * stride) as usize])
                .collect();
        }
        values
    };
    let first = c.evaluate_validated(parameters[0])?.point;
    *evaluations += 1;
    let mut seed = [
        (domains[0][0] + domains[0][1]) * 0.5,
        (domains[1][0] + domains[1][1]) * 0.5,
    ];
    let mut first_sample: Option<[f64; 2]> = None;
    let mut best = f64::INFINITY;
    let first_scale_sq = first.iter().map(|value| value * value).sum::<f64>().max(1.);
    'starts: for u in starts(0) {
        for v in starts(1) {
            let mut trial = [u, v];
            let projected = project_point(
                s,
                &first,
                &mut trial,
                domains,
                periods,
                limits.max_iterations,
                evaluations,
            )?;
            let lifted = s.evaluate_across_seam(projected[0], projected[1])?.point;
            let error = lifted
                .iter()
                .zip(&first)
                .map(|(left, right)| (left - right) * (left - right))
                .sum::<f64>()
                .sqrt();
            if error < best {
                best = error;
                seed = projected;
                first_sample = Some(projected);
                // Every start that reaches the same point is an equally
                // valid inverse; once one is at machine precision, the
                // remaining branches cannot improve the seed.
                if error * error <= 1e-26 * first_scale_sq {
                    break 'starts;
                }
            }
        }
    }
    let mut uv = Vec::with_capacity(parameters.len());
    for (index, &t) in parameters.iter().enumerate() {
        let sample = if index == 0 {
            first_sample.unwrap_or(seed)
        } else {
            let point = c.evaluate_validated(t)?.point;
            *evaluations += 1;
            project_point(
                s,
                &point,
                &mut seed,
                domains,
                periods,
                limits.max_iterations,
                evaluations,
            )?
        };
        uv.push(sample.to_vec());
    }
    if uv.len() >= 2 {
        if let Some(axis) = singular_chart_axis(s, &uv[0]) {
            let value = uv[1][axis];
            uv[0][axis] = value;
        }
        let last = uv.len() - 1;
        if let Some(axis) = singular_chart_axis(s, &uv[last]) {
            let value = uv[last - 1][axis];
            uv[last][axis] = value;
        }
    }
    for axis in 0..2 {
        let Some(period) = periods[axis] else {
            continue;
        };
        let min = uv.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
        let max = uv.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
        if !(max - min).is_finite() || max - min > period * (1. + 1e-6) {
            continue;
        }
        let shift = -((min - domains[axis][0]) / period).round() * period;
        if shift != 0. {
            for point in &mut uv {
                point[axis] += shift;
            }
        }
        // A curve lying on the seam lands beside the boundary by rounding only.
        // Put it on the boundary, so that plain evaluation accepts it; the
        // agreement proof judges the result either way.
        for point in &mut uv {
            for bound in domains[axis] {
                if (point[axis] - bound).abs() <= period * SEAM_ROUNDING {
                    point[axis] = bound;
                }
            }
        }
    }
    Ok(uv)
}

/// Share of a period that counts as rounding at the seam.
const SEAM_ROUNDING: f64 = 1e-12;
const LINES_BEFORE_CUBICS: usize = 1;
/// A straight piece tried before the cubics must follow a chart line, not just
/// pass inside a coarse file tolerance where a cubic would be far closer.
const CHART_LINE_TOLERANCE: f64 = 1e-7;

/// How many clock places a proposal is looked at before its proof.
const LOOKS: usize = 64;

/// A clock place where a proposal plainly leaves the curve. One evaluated point
/// is enough to turn a proposal down, while its proof first composes the whole
/// curve with the surface.
fn plain_miss(c: &Curve, p: &Curve, s: &Surface, tolerance: f64) -> Option<f64> {
    let limit = tolerance * (1. + 1e-6);
    let ([a, b], [pa, pb]) = (c.domain(), p.domain());
    // Halves first, then quarters: a wrong proposal is mostly wrong everywhere.
    let mut step = LOOKS;
    while step > 1 {
        for k in (step / 2..LOOKS).step_by(step) {
            let t = k as f64 / LOOKS as f64;
            let at = p.evaluate_validated(pa + (pb - pa) * t).ok()?.point;
            let on = s.evaluate_across_seam(at[0], at[1]).ok()?.point;
            let point = c.evaluate_validated(a + (b - a) * t).ok()?.point;
            let d = sub(&point, &on);
            if dot(d, d) > limit * limit {
                return Some(t);
            }
        }
        step /= 2;
    }
    None
}

/// The proof of a proposal, or a mismatch seen without one.
fn judge(c: &Curve, p: &Curve, s: &Surface, tolerance: f64, cells: usize) -> Result<Agreement> {
    if let Some(t) = plain_miss(c, p, s, tolerance) {
        return Ok(Agreement {
            status: Status::Mismatch,
            cells: 1,
            witness: Some(t),
            witness_distance: None,
        });
    }
    curve_surface_agreement::verify(c, p, s, false, tolerance, cells)
}

/// Find a UV representation, not a unique/nearest inverse. Affine candidates
/// retain degree, weights and knots. General candidates use bounded Newton
/// proposals and dyadic polylines. Every accepted pcurve passes the same full
/// continuous original-surface verifier; samples never certify the result.
/// Ambiguous projections, missing coverage or budget exhaustion remain unproven.
pub fn project(c: &Curve, s: &Surface, limits: Limits) -> Result<Report> {
    c.validate()?;
    s.validate()?;
    check(
        c.control_points[0].len() == 3
            && limits.tolerance.is_finite()
            && limits.tolerance > 0.
            && (1..=256).contains(&limits.max_segments)
            && (1..=64).contains(&limits.max_iterations)
            && (1..=1000000).contains(&limits.agreement_cells),
        "Pullback requires 3D curve, positive tolerance and bounded work",
    )?;
    let mut out = Report {
        pcurve: None,
        agreement: None,
        agreement_cells: 0,
        evaluations: 0,
        within_tolerance: false,
    };
    if let Some(p) = affine_candidate(c, s) {
        let p = projected_graph::compact_line(&p).unwrap_or(p);
        let proof = judge(
            c,
            &p,
            s,
            limits.tolerance,
            limits.agreement_cells.min(100000),
        )?;
        out.agreement_cells += proof.cells;
        if proof.status == Status::WithinTolerance {
            out.within_tolerance = true;
            out.pcurve = Some(p);
            out.agreement = Some(proof);
            return Ok(out);
        }
        out.agreement = Some(proof);
        // Roundoff at an original chart edge may put an affine proposal pole
        // just outside its domain. Clipping is another geometry proposal only:
        // the entire ORIGINAL spatial curve must still pass the fresh lift.
        let d = domains(s);
        let mut bounded = p.clone();
        for pole in &mut bounded.control_points {
            for k in 0..2 {
                pole[k] = pole[k].clamp(d[k][0], d[k][1]);
            }
        }
        if bounded != p && out.agreement_cells < limits.agreement_cells {
            let proof = judge(
                c,
                &bounded,
                s,
                limits.tolerance,
                (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(100000),
            )?;
            out.agreement_cells += proof.cells;
            if proof.status == Status::WithinTolerance {
                out.within_tolerance = true;
                out.pcurve = Some(bounded);
                out.agreement = Some(proof);
                return Ok(out);
            }
            out.agreement = Some(proof);
        }
    }
    let (graphs, evaluations) = projected_graph::candidates(c, s)?;
    out.evaluations += evaluations;
    for mut p in graphs {
        if out.agreement_cells == limits.agreement_cells {
            return Ok(out);
        }
        // An original-edge endpoint evaluation can lie a few ulps beyond
        // an exact chart edge. Bounding is a new proposal, never authority:
        // verify the ENTIRE unchanged world curve on the original chart.
        let domain = domains(s);
        for pole in &mut p.control_points {
            for k in 0..2 {
                pole[k] = pole[k].clamp(domain[k][0], domain[k][1]);
            }
        }
        if let Some(line) = projected_graph::compact_line(&p) {
            p = line;
        }
        let proof = judge(
            c,
            &p,
            s,
            limits.tolerance,
            (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(4096),
        )?;
        out.agreement_cells += proof.cells;
        if proof.status == Status::WithinTolerance {
            out.within_tolerance = true;
            out.pcurve = Some(p);
            out.agreement = Some(proof);
            return Ok(out);
        }
        out.agreement = Some(proof);
    }
    let mut segments = 1;
    loop {
        if out.agreement_cells == limits.agreement_cells {
            return Ok(out);
        }
        let (_, points) = sample_source(c, s, segments, limits, &mut out.evaluations)?;
        let mut p = Curve::from_polyline(points)?;
        // Preserve the sampled normalized source traversal exactly.
        p.knots = std::iter::once(0.)
            .chain((0..=segments).map(|i| i as f64 / segments as f64))
            .chain(std::iter::once(1.))
            .collect();
        p.validate()?;
        let cubics_next =
            segments == LINES_BEFORE_CUBICS && c.degree > 1 && limits.max_segments >= 16;
        let tolerance = if cubics_next {
            limits.tolerance.min(CHART_LINE_TOLERANCE)
        } else {
            limits.tolerance
        };
        let proof = judge(
            c,
            &p,
            s,
            tolerance,
            (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(100000),
        )?;
        out.agreement_cells += proof.cells;
        let admitted = proof.status == Status::WithinTolerance;
        out.agreement = Some(proof);
        if admitted {
            out.within_tolerance = true;
            out.pcurve = Some(p);
            return Ok(out);
        }
        // A straight piece on a chart line keeps later normal checks simple;
        // cubics are for curves that need many pieces.
        if cubics_next && out.agreement_cells < limits.agreement_cells {
            let h = hermite::hermite_proposal(c, s, limits, &mut out)?;
            if let Some((p, proof)) = h {
                out.within_tolerance = true;
                out.pcurve = Some(p);
                out.agreement = Some(proof);
                return Ok(out);
            }
        }
        if segments * 2 > limits.max_segments || segments * 2 >= 256 {
            return Ok(out);
        }
        segments *= 2;
    }
}
