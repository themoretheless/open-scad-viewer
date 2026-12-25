//! Certified Hermite proposals in the source clock, including the per-span
//! fallback for rational arcs whose source clock has slope kinks at knots.
use super::*;

/// Try per-span Hermite proposals first for multi-span rational quadratics.
/// The caller already owns the admission decision; this only proposes and
/// verifies candidates in the bounded agreement budget.
fn piecewise_first(
    c: &Curve,
    s: &Surface,
    span_count: usize,
    limits: Limits,
    out: &mut Report,
) -> Result<Option<(Curve, Agreement)>> {
    // An open rational arc (at most three authored spans) certifies with
    // three cubic pieces per span; a closed four-span turn needs four.
    let candidates: &[usize] = if span_count <= 3 { &[3, 4, 8] } else { &[4, 8] };
    for &per_span in candidates {
        if span_count * per_span > limits.max_segments || out.agreement_cells >= limits.agreement_cells {
            continue;
        }
        if let Ok(p) = piecewise_hermite_pcurve(c, s, per_span, limits, &mut out.evaluations) {
            let proof = curve_surface_agreement::verify(
                c,
                &p,
                s,
                false,
                limits.tolerance,
                (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(100000),
            )?;
            out.agreement_cells += proof.cells;
            if proof.status == Status::WithinTolerance {
                return Ok(Some((p, proof)));
            }
            out.agreement = Some(proof);
        }
    }
    Ok(None)
}

/// Breakpoints of the source curve: its distinct clamped interior knots.
fn source_breaks(c: &Curve) -> Vec<f64> {
    let [a, b] = c.domain();
    let mut breaks = vec![a];
    if c.knots.len() == c.control_points.len() + c.degree + 1 {
        for &knot in &c.knots[c.degree + 1..c.control_points.len()] {
            if knot > a && knot < b && breaks.last().is_some_and(|last| *last < knot) {
                breaks.push(knot);
            }
        }
    }
    breaks.push(b);
    breaks
}

/// Lift the source derivative to chart coordinates at one sample, using the
/// one-sided source slope when the sample lies on an interior source knot whose
/// two-sided derivative is unavailable.
fn lifted_slope(
    c: &Curve,
    s: &Surface,
    parameters: &[f64],
    uv: &[Vec<f64>],
    index: usize,
    side: f64,
    evaluations: &mut usize,
) -> Result<[f64; 2]> {
    let [a, b] = c.domain();
    let t = parameters[index];
    let mut ce = c.evaluate_validated(t)?;
    *evaluations += 1;
    if ce.d1.is_none() {
        let mut eps = (b - a) * 1e-6;
        for _ in 0..6 {
            let probe = if side >= 0. { (t + eps).min(b) } else { (t - eps).max(a) };
            if probe == t {
                eps *= 10.;
                continue;
            }
            let candidate = c.evaluate_validated(probe)?;
            *evaluations += 1;
            if candidate.d1.is_some() {
                ce = candidate;
                break;
            }
            eps *= 10.;
        }
    }
    let domains = domains(s);
    let periods = chart_periods(s, domains);
    let spans = [domains[0][1] - domains[0][0], domains[1][1] - domains[1][0]];
    let (u, v) = (uv[index][0], uv[index][1]);
    let mut e = s.evaluate_across_seam(u, v)?;
    *evaluations += 1;
    if e.first_derivatives().is_none() {
        'recover: for du in [0., 1., -1.] {
            for dv in [0., 1., -1.] {
                if du == 0. && dv == 0. {
                    continue;
                }
                let pu = if periods[0].is_none() {
                    (u + du * spans[0] * 1e-9).clamp(domains[0][0], domains[0][1])
                } else {
                    u + du * spans[0] * 1e-9
                };
                let pv = if periods[1].is_none() {
                    (v + dv * spans[1] * 1e-9).clamp(domains[1][0], domains[1][1])
                } else {
                    v + dv * spans[1] * 1e-9
                };
                let candidate = s.evaluate_across_seam(pu, pv)?;
                *evaluations += 1;
                if candidate.first_derivatives().is_some() {
                    e = candidate;
                    break 'recover;
                }
            }
        }
    }
    if let (Some((du, dv)), Some(d1)) = (e.first_derivatives(), ce.d1.as_deref())
        && let Some(direction) = invert(du, dv, [d1[0], d1[1], d1[2]])
    {
        return Ok(direction);
    }
    let neighbor = if side >= 0. {
        (index + 1).min(parameters.len() - 1)
    } else {
        index.saturating_sub(1)
    };
    let neighbor = if neighbor == index {
        if index > 0 { index - 1 } else { 1.min(parameters.len() - 1) }
    } else {
        neighbor
    };
    let dt = parameters[neighbor] - t;
    Ok(std::array::from_fn(|k| (uv[neighbor][k] - uv[index][k]) / dt))
}

/// Piecewise cubic Hermite pcurve with lifted derivatives at every sample.
/// Rational circular arcs have a non-uniform clock and a slope change at span
/// joins that a single C2 polynomial interpolant cannot track below the feature
/// tolerance; breaking at the source knots and using one-sided slopes there
/// restores fourth-order accuracy inside each rational span.
fn piecewise_hermite_pcurve(
    c: &Curve,
    s: &Surface,
    per_span: usize,
    limits: Limits,
    evaluations: &mut usize,
) -> Result<Curve> {
    let breaks = source_breaks(c);
    let mut parameters = Vec::new();
    for (index, span) in breaks.windows(2).enumerate() {
        let [t0, t1] = [span[0], span[1]];
        for step in 0..=per_span {
            if index > 0 && step == 0 {
                continue;
            }
            parameters.push(t0 + (t1 - t0) * step as f64 / per_span as f64);
        }
    }
    let uv = sample_parameters(c, s, &parameters, limits, evaluations)?;
    let mut control_points: Vec<Vec<f64>> = Vec::new();
    for segment in 1..parameters.len() {
        let h = parameters[segment] - parameters[segment - 1];
        let p0 = &uv[segment - 1];
        let p3 = &uv[segment];
        let d0 = lifted_slope(c, s, &parameters, &uv, segment - 1, 1., evaluations)?;
        let d1 = lifted_slope(c, s, &parameters, &uv, segment, -1., evaluations)?;
        let p1: Vec<f64> = (0..2).map(|k| p0[k] + h / 3. * d0[k]).collect();
        let p2: Vec<f64> = (0..2).map(|k| p3[k] - h / 3. * d1[k]).collect();
        if segment == 1 {
            control_points.push(p0.clone());
        }
        control_points.push(p1);
        control_points.push(p2);
        control_points.push(p3.clone());
    }
    let count = parameters.len();
    let mut knots = vec![parameters[0]; 4];
    for &t in &parameters[1..count - 1] {
        knots.extend([t, t, t]);
    }
    knots.extend([parameters[count - 1]; 4]);
    let weights = vec![1.; control_points.len()];
    let pcurve = Curve {
        degree: 3,
        knots,
        control_points,
        weights,
        periodic: false,
    };
    pcurve.validate()?;
    Ok(pcurve)
}

/// Certified Hermite proposals in the source clock: C2 interpolation first,
/// then piecewise Hermite broken at rational span knots when the clock has a
/// slope kink. The caller owns the final acceptance decision.
pub(super) fn hermite_proposal(
    c: &Curve,
    s: &Surface,
    limits: Limits,
    out: &mut Report,
) -> Result<Option<(Curve, Agreement)>> {
    // A polyline through one full turn cannot reach feature tolerance inside
    // the bounded segment budget, while a C2 interpolant of the same samples
    // converges orders faster.  The interpolant keeps the source clock.
    // Straight edges keep their linear parameter trace; a cubic proposal would
    // break callers that expect an affine pcurve for a line.
    if c.degree > 1 && limits.max_segments >= 16 && out.agreement_cells < limits.agreement_cells {
        // A rational arc is not uniformly parameterized by its source clock.
        // Endpoint slopes from one cell chord are only first-order accurate and
        // dominate the error near both ends, so refine them with a one-sided
        // three-point difference before a cubic Hermite fit; densify the sample
        // grid only when the sparser interpolant fails certification.
        let domains_chart = domains(s);
        let periods = chart_periods(s, domains_chart);
        let span_count = source_breaks(c).len().saturating_sub(1).max(1);
        // A rational quadratic arc crossing several source spans has a clock
        // kink at every span join. A single global C2 interpolant needs up to
        // 32 segments before it certifies; breaking at the authored joins with
        // one-sided lifted slopes restores fourth-order accuracy per span and
        // reaches the same proof with far fewer cells.
        let mut tried_piecewise = false;
        if c.degree == 2 && span_count >= 3 {
            tried_piecewise = true;
            if let Some(found) = piecewise_first(c, s, span_count, limits, out)? {
                return Ok(Some(found));
            }
        }
        let project_at = |t: f64, seed: &mut [f64; 2], evaluations: &mut usize| -> Result<[f64; 2]> {
            let point = c.evaluate_validated(t)?.point;
            *evaluations += 1;
            project_point(
                s,
                &point,
                seed,
                domains_chart,
                periods,
                limits.max_iterations,
                evaluations,
            )
        };
        let mut segments = if limits.tolerance < 1e-3 {
            32
        } else if s.degree_u + s.degree_v >= 4 {
            // Higher-order surface spans carry more expensive composition
            // bounds; a denser initial proposal saves more cells than it costs.
            32
        } else {
            16
        };
        while segments <= 64 {
            if segments > limits.max_segments || out.agreement_cells >= limits.agreement_cells {
                if segments > limits.max_segments { break; }
                segments *= 2;
                continue;
            }
            let (parameters, uv) = sample_source(c, s, segments, limits, &mut out.evaluations)?;
            let step = parameters[1] - parameters[0];
            let delta = step * 0.01;
            let slope = |from: &[f64], to: &[f64], scale: f64| -> Vec<f64> {
                from.iter()
                    .zip(to)
                    .map(|(left, right)| (right - left) / scale)
                    .collect()
            };
            let mut start_tangent = slope(&uv[0], &uv[1], step);
            let mut end_tangent = slope(&uv[uv.len() - 2], &uv[uv.len() - 1], step);
            let mut seed_start = [uv[0][0], uv[0][1]];
            let mut seed_end = [uv[uv.len() - 1][0], uv[uv.len() - 1][1]];
            if let (Ok(near_start), Ok(nearer_start)) = (
                project_at(parameters[0] + delta, &mut seed_start, &mut out.evaluations),
                project_at(parameters[0] + 2. * delta, &mut seed_start, &mut out.evaluations),
            ) {
                start_tangent = (0..uv[0].len())
                    .map(|k| (-3. * uv[0][k] + 4. * near_start[k] - nearer_start[k]) / (2. * delta))
                    .collect();
            }
            if let (Ok(near_end), Ok(nearer_end)) = (
                project_at(parameters[parameters.len() - 1] - delta, &mut seed_end, &mut out.evaluations),
                project_at(
                    parameters[parameters.len() - 1] - 2. * delta,
                    &mut seed_end,
                    &mut out.evaluations,
                ),
            ) {
                end_tangent = (0..uv[0].len())
                    .map(|k| {
                        (3. * uv[uv.len() - 1][k] - 4. * near_end[k] + nearer_end[k]) / (2. * delta)
                    })
                    .collect();
            }
            if let Ok(p) =
                interpolate_curve_with_end_tangents(&parameters, &uv, &start_tangent, &end_tangent)
            {
                let proof = curve_surface_agreement::verify(
                    c,
                    &p,
                    s,
                    false,
                    limits.tolerance,
                    (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(100000),
                )?;
                out.agreement_cells += proof.cells;
                if proof.status == Status::WithinTolerance {
                    return Ok(Some((p, proof)));
                }
                out.agreement = Some(proof);
            }
            segments *= 2;
        }
        for per_span in [8usize, 16, 32] {
            if (tried_piecewise && per_span == 8)
                || span_count * per_span > limits.max_segments
                || out.agreement_cells >= limits.agreement_cells
            {
                continue;
            }
            if let Ok(p) = piecewise_hermite_pcurve(c, s, per_span, limits, &mut out.evaluations) {
                let proof = curve_surface_agreement::verify(
                    c,
                    &p,
                    s,
                    false,
                    limits.tolerance,
                    (limits.agreement_cells.saturating_sub(out.agreement_cells)).min(100000),
                )?;
                out.agreement_cells += proof.cells;
                if proof.status == Status::WithinTolerance {
                    return Ok(Some((p, proof)));
                }
                out.agreement = Some(proof);
            }
        }
    }
    Ok(None)
}

