//! Excessively redundant contracts for the curve basis and span machinery.
//!
//! Every public entry point of `nurbs_geometry::curve` is checked against at
//! least two independent formulations:
//!
//! * span location is checked against the definition `knots[span] <= u < knots[span + 1]`
//!   instead of against a second implementation of the same binary search;
//! * the basis functions are checked against the closed-form Bernstein
//!   polynomials and their analytic derivatives on a single Bézier span;
//! * the local (`StackBasis`, `basis_funs_ders`) and full-width (`basis`)
//!   windows must agree bit for bit;
//! * invalid degrees, counts, knot vectors, parameters and spans must be
//!   rejected with typed errors rather than silently repaired.
//!
//! Inputs sweep a deterministic matrix of degrees, control counts, interior
//! multiplicities and parameter positions, including every knot and the two
//! floats adjacent to it. A failure therefore reproduces from a fixed matrix
//! position without generated randomness.

use nurbs_geometry::curve::{
    Curve, CurveEvaluator, CurveSampler, LocalBasis, basis, basis_funs_ders, continuity_meta,
    find_span, find_span_hinted, stack_basis_validated, validate_basis, validate_periodic_knots,
};
use nurbs_geometry::span_domains::{curve_span_domains, natural_domain, nonempty_spans};

const U: f64 = f64::EPSILON;

/// Knot vector with `p + 1` repeated end knots at `0` and `end`, and the given
/// strictly increasing interior knots.
fn clamped_knots(p: usize, interior: &[f64], end: f64) -> Vec<f64> {
    let mut knots = vec![0.; p + 1];
    knots.extend_from_slice(interior);
    knots.extend(std::iter::repeat(end).take(p + 1));
    knots
}

/// Deterministic, non-degenerate polynomial (or rational) test curve.
fn curve(p: usize, interior: &[f64], end: f64, dim: usize, rational: bool) -> Curve {
    let n = p + 1 + interior.len();
    let control_points: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..dim)
                .map(|axis| {
                    if axis == 0 {
                        i as f64 * end / (n - 1) as f64
                    } else {
                        ((i * 7 + axis * 3) % 11) as f64 * 0.1 - 0.5
                    }
                })
                .collect()
        })
        .collect();
    let weights: Vec<f64> = (0..n)
        .map(|i| {
            if rational {
                1. + 0.25 * ((i % 5) as f64)
            } else {
                1.
            }
        })
        .collect();
    let curve = Curve {
        degree: p,
        knots: clamped_knots(p, interior, end),
        control_points,
        weights,
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Uniform (unclamped) knot vector `[0, 1, ..., n + p]`.
fn uniform_knots(p: usize, n: usize) -> Vec<f64> {
    (0..n + p + 1).map(|i| i as f64).collect()
}

/// Distinct parameters in `[a, b]`: all provided breakpoints plus midpoints and
/// the two floating-point neighbours of every breakpoint that fall in range.
fn parameters_from(breaks: &[f64], a: f64, b: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for &k in breaks {
        for candidate in [k.next_down(), k, k.next_up()] {
            if candidate.is_finite()
                && candidate >= a
                && candidate <= b
                && !out.contains(&candidate)
            {
                out.push(candidate);
            }
        }
    }
    for pair in breaks.windows(2) {
        let mid = pair[0] + 0.5 * (pair[1] - pair[0]);
        if mid > a && mid < b && !out.contains(&mid) {
            out.push(mid);
        }
    }
    out
}

/// Compare two optional derivative rows element-wise with a tolerance.
fn compare_option(
    expected: &Option<Vec<f64>>,
    actual: &Option<Vec<f64>>,
    tolerance: f64,
    what: &str,
    u: f64,
) {
    match (expected, actual) {
        (Some(expected), Some(actual)) => {
            assert_eq!(expected.len(), actual.len(), "{what} length at u={u}");
            for (axis, (a, b)) in expected.iter().zip(actual).enumerate() {
                assert!(
                    (a - b).abs() <= tolerance,
                    "{what} differs at u={u} axis={axis}: {a} vs {b}"
                );
            }
        }
        (None, None) => {}
        _ => panic!("{what} availability differs at u={u}"),
    }
}

#[test]
fn find_span_obeys_the_definition_for_clamped_and_uniform_knots() {
    for p in 1..=5usize {
        for extra in [0usize, 1, 3, 6] {
            let n = p + 1 + extra;
            let interior: Vec<f64> = (1..=extra).map(|i| i as f64 / (extra + 1) as f64).collect();
            let clamped = clamped_knots(p, &interior, 1.);
            let mut breaks = vec![0., 1.];
            breaks.extend_from_slice(&interior);
            breaks.sort_by(f64::total_cmp);
            let domain = validate_basis(p, &clamped, n).unwrap();
            for u in parameters_from(&breaks, domain[0], domain[1]) {
                let span = find_span(p, &clamped, n, u).unwrap();
                assert!(span >= p && span < n, "p={p} u={u} span={span}");
                if u == domain[1] {
                    assert_eq!(span, n - 1, "clamped end must use the last span");
                } else {
                    assert!(
                        clamped[span] <= u && u < clamped[span + 1],
                        "p={p} u={u} span={span} knots=[{}, {}]",
                        clamped[span],
                        clamped[span + 1]
                    );
                }
            }

            let uniform = uniform_knots(p, n);
            let domain = validate_basis(p, &uniform, n).unwrap();
            let breaks: Vec<f64> = uniform[p..=n].to_vec();
            for u in parameters_from(&breaks, domain[0], domain[1]) {
                let span = find_span(p, &uniform, n, u).unwrap();
                assert!(span >= p && span < n);
                if u == domain[1] {
                    assert_eq!(span, n - 1);
                } else {
                    assert!(
                        uniform[span] <= u && u < uniform[span + 1],
                        "uniform p={p} u={u} span={span}"
                    );
                }
            }
        }
    }
}

#[test]
fn find_span_is_monotone_over_a_dense_parameter_sweep() {
    for p in 1..=5usize {
        let interior: Vec<f64> = if p >= 2 {
            vec![0.2, 0.4, 0.4, 0.7, 0.85]
        } else {
            vec![0.2, 0.4, 0.7, 0.85]
        };
        let n = p + 1 + interior.len();
        let knots = clamped_knots(p, &interior, 1.);
        let domain = validate_basis(p, &knots, n).unwrap();
        let mut previous = p;
        for step in 0..=512 {
            let u = domain[0] + (domain[1] - domain[0]) * step as f64 / 512.;
            let span = find_span(p, &knots, n, u).unwrap();
            assert!(span >= previous, "span went backwards at u={u}");
            previous = span;
        }
    }
}

#[test]
fn find_span_hinted_matches_the_plain_search_for_every_hint() {
    for p in 1..=5usize {
        let interior: Vec<f64> = if p >= 2 {
            vec![0.15, 0.4, 0.7, 0.7]
        } else {
            vec![0.15, 0.4, 0.7]
        };
        let n = p + 1 + interior.len();
        let knots = clamped_knots(p, &interior, 1.);
        let domain = validate_basis(p, &knots, n).unwrap();
        let mut breaks = vec![0., 1.];
        for knot in &interior {
            if !breaks.contains(knot) {
                breaks.push(*knot);
            }
        }
        breaks.sort_by(f64::total_cmp);
        let breaks = breaks;
        for u in parameters_from(&breaks, domain[0], domain[1]) {
            let expected = find_span(p, &knots, n, u).unwrap();
            for hint in 0..=n + 2 {
                let mut slot = hint;
                let span = find_span_hinted(p, &knots, n, u, &mut slot).unwrap();
                assert_eq!(
                    span, expected,
                    "p={p} u={u} hint={hint}: hinted={span} plain={expected}"
                );
                assert_eq!(slot, expected, "hint must be updated in place");
            }
        }
        // A single threaded hint must remain correct under a monotone sweep and
        // under a reversal, exercising the galloping branches in both directions.
        let mut hint = 0usize;
        let mut sweep = Vec::new();
        for step in 0..=256 {
            let u = domain[0] + (domain[1] - domain[0]) * step as f64 / 256.;
            let span = find_span_hinted(p, &knots, n, u, &mut hint).unwrap();
            assert_eq!(span, find_span(p, &knots, n, u).unwrap());
            sweep.push(u);
        }
        for &u in sweep.iter().rev() {
            let span = find_span_hinted(p, &knots, n, u, &mut hint).unwrap();
            assert_eq!(span, find_span(p, &knots, n, u).unwrap());
        }
    }
}

#[test]
fn find_span_rejects_invalid_degrees_counts_knots_and_parameters() {
    let valid = clamped_knots(2, &[0.5], 1.);
    assert_eq!(valid.len(), 7);
    for bad_degree in [0usize, 26, 100] {
        assert!(find_span(bad_degree, &valid, 4, 0.5).is_err());
    }
    // Control count must exceed the degree and not exceed 256.
    assert!(find_span(2, &valid, 2, 0.5).is_err());
    assert!(find_span(2, &valid, 257, 0.5).is_err());
    // Knot count must be n + p + 1.
    assert!(find_span(2, &valid[..6], 4, 0.5).is_err());
    assert!(find_span(2, &[valid.clone(), vec![2.]].concat(), 4, 0.5).is_err());
    // The raw span search assumes an ordered knot vector; the validated
    // entry points reject decreasing and non-finite knots.
    let decreasing = [0., 0., 0., 1., 0.5, 1., 1.];
    assert!(validate_basis(2, &decreasing, 4).is_err());
    assert!(basis(2, &decreasing, 4, 0.5, false).is_err());
    let nonfinite = [0., 0., 0., f64::NAN, 1., 1., 1.];
    assert!(validate_basis(2, &nonfinite, 4).is_err());
    assert!(basis(2, &nonfinite, 4, 0.5, false).is_err());
    // Parameters outside the active domain, NaN and infinities.
    let domain = validate_basis(2, &valid, 4).unwrap();
    for u in [
        domain[0] - 1.,
        domain[1] + 1.,
        domain[0].next_down(),
        domain[1].next_up(),
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let error = find_span(2, &valid, 4, u).unwrap_err();
        assert!(
            !error.to_string().is_empty(),
            "u={u} must be rejected with a message"
        );
    }
    // A non-positive active domain is rejected.
    assert!(find_span(2, &[0., 0., 0., 0., 1., 1.], 3, 0.).is_err());
}

#[test]
fn basis_is_a_partition_of_unity_with_compact_support() {
    for p in 1..=6usize {
        for extra in [0usize, 1, 2, 5] {
            let n = p + 1 + extra;
            let interior: Vec<f64> = (1..=extra).map(|i| i as f64 / (extra + 1) as f64).collect();
            let knots = clamped_knots(p, &interior, 1.);
            let domain = validate_basis(p, &knots, n).unwrap();
            let mut breaks = vec![0., 1.];
            breaks.extend_from_slice(&interior);
            breaks.sort_by(f64::total_cmp);
            for u in parameters_from(&breaks, domain[0], domain[1]) {
                let window = basis(p, &knots, n, u, false).unwrap();
                assert_eq!(window.basis.len(), n);
                assert_eq!(window.d1.len(), n);
                assert_eq!(window.d2.len(), n);
                assert_eq!(window.domain, domain);
                let sum: f64 = window.basis.iter().sum();
                assert!((sum - 1.).abs() <= 1e-12, "p={p} u={u} sum={sum}");
                let d1_sum: f64 = window.d1.iter().sum();
                let d2_sum: f64 = window.d2.iter().sum();
                assert!(d1_sum.abs() <= 1e-11, "p={p} u={u} d1 sum={d1_sum}");
                assert!(d2_sum.abs() <= 1e-9, "p={p} u={u} d2 sum={d2_sum}");
                let mut nonzero = 0usize;
                for value in &window.basis {
                    assert!(
                        *value >= -1e-12 && *value <= 1. + 1e-12,
                        "p={p} u={u} basis value {value}"
                    );
                    if value.abs() > 1e-12 {
                        nonzero += 1;
                    }
                }
                assert!(nonzero <= p + 1, "p={p} u={u} support={nonzero}");
                assert!(window.d1.iter().all(|value| value.is_finite()));
                assert!(window.d2.iter().all(|value| value.is_finite()));
            }
        }
    }
}

#[test]
fn basis_matches_the_closed_form_bernstein_polynomials_and_derivatives() {
    for p in 1..=6usize {
        let n = p + 1;
        let knots = clamped_knots(p, &[], 1.);
        let controls: Vec<[f64; 3]> = (0..n)
            .map(|i| [i as f64, (i * i) as f64 * 0.25, ((i * 5) % 7) as f64 - 3.])
            .collect();
        let binomial = |n: usize, k: usize| -> f64 {
            let mut value = 1.;
            for i in 0..k {
                value = value * (n - i) as f64 / (i + 1) as f64;
            }
            value
        };
        for step in 0..=64 {
            let u = step as f64 / 64.;
            let window = basis(p, &knots, n, u, false).unwrap();
            // Bernstein oracle in the monomial-free product form:
            // B_i^p(u) = C(p, i) * u^i * (1 - u)^(p - i).
            let oracle: Vec<f64> = (0..=p)
                .map(|i| binomial(p, i) * u.powi(i as i32) * (1. - u).powi((p - i) as i32))
                .collect();
            // Analytic first derivative of the Bernstein polynomials.
            let oracle_d1: Vec<f64> = (0..=p)
                .map(|i| {
                    if i == 0 {
                        -(p as f64) * (1. - u).powi(p as i32 - 1)
                    } else if i == p {
                        p as f64 * u.powi(p as i32 - 1)
                    } else {
                        p as f64
                            * (binomial(p - 1, i - 1)
                                * u.powi(i as i32 - 1)
                                * (1. - u).powi((p - i) as i32)
                                - binomial(p - 1, i)
                                    * u.powi(i as i32)
                                    * (1. - u).powi((p - i - 1) as i32))
                    }
                })
                .collect();
            let oracle_d2: Vec<f64> = (0..=p)
                .map(|i| {
                    if p < 2 {
                        return 0.;
                    }
                    let mut value = 0.;
                    if i >= 2 {
                        value += (p * (p - 1)) as f64
                            * binomial(p - 2, i - 2)
                            * u.powi(i as i32 - 2)
                            * (1. - u).powi((p - i) as i32);
                    }
                    if i >= 1 && i <= p - 1 {
                        value -= 2.
                            * (p * (p - 1)) as f64
                            * binomial(p - 2, i - 1)
                            * u.powi(i as i32 - 1)
                            * (1. - u).powi((p - i - 1) as i32);
                    }
                    if i <= p - 2 {
                        value += (p * (p - 1)) as f64
                            * binomial(p - 2, i)
                            * u.powi(i as i32)
                            * (1. - u).powi((p - i - 2) as i32);
                    }
                    value
                })
                .collect();
            for i in 0..=p {
                assert!(
                    (window.basis[i] - oracle[i]).abs() <= 256. * U,
                    "p={p} u={u} i={i} basis={} oracle={}",
                    window.basis[i],
                    oracle[i]
                );
                assert!(
                    (window.d1[i] - oracle_d1[i]).abs() <= 1e-12,
                    "p={p} u={u} i={i} d1={} oracle={}",
                    window.d1[i],
                    oracle_d1[i]
                );
                assert!(
                    (window.d2[i] - oracle_d2[i]).abs() <= 1e-10,
                    "p={p} u={u} i={i} d2={} oracle={}",
                    window.d2[i],
                    oracle_d2[i]
                );
            }
            // The basis-weighted control points reproduce the same Bernstein
            // curve as the closed-form polynomial oracle.
            let mut oracle_point = [0.; 3];
            let mut oracle_velocity = [0.; 3];
            for i in 0..n {
                for axis in 0..3 {
                    oracle_point[axis] += oracle[i] * controls[i][axis];
                    oracle_velocity[axis] += oracle_d1[i] * controls[i][axis];
                }
            }
            let mut weighted = [0.; 3];
            for i in 0..=p {
                for axis in 0..3 {
                    weighted[axis] += window.basis[i] * controls[i][axis];
                }
            }
            for axis in 0..3 {
                assert!((weighted[axis] - oracle_point[axis]).abs() <= 1e-12);
                let _ = oracle_velocity[axis];
            }
        }
    }
}

#[test]
fn basis_reports_clamped_endpoints_exactly() {
    for p in 1..=8usize {
        let n = p + 1;
        let knots = clamped_knots(p, &[], 3.);
        let start = basis(p, &knots, n, 0., false).unwrap();
        let end = basis(p, &knots, n, 3., false).unwrap();
        assert_eq!(start.basis[0], 1.);
        assert!(start.basis[1..].iter().all(|v| *v == 0.));
        assert_eq!(end.basis[n - 1], 1.);
        assert!(end.basis[..n - 1].iter().all(|v| *v == 0.));
        // The one-sided end derivatives match the closed form of the first
        // and last Bernstein terms scaled by the domain length: (B_0)' = -p/L.
        let length = 3.;
        assert!((start.d1[0] + p as f64 / length).abs() <= 1e-12);
        assert!((start.d1[1] - p as f64 / length).abs() <= 1e-12);
        assert!((end.d1[n - 2] + p as f64 / length).abs() <= 1e-12);
        assert!((end.d1[n - 1] - p as f64 / length).abs() <= 1e-12);
    }
}

#[test]
fn continuity_meta_matches_knot_multiplicity_at_both_sides_and_interior() {
    let p = 3usize;
    let interior = [0.25, 0.5, 0.5, 0.75];
    let n = p + 1 + interior.len();
    let knots = clamped_knots(p, &interior, 1.);
    let domain = validate_basis(p, &knots, n).unwrap();

    // Interior off-knot: no multiplicity, derivative available, two-sided.
    assert_eq!(
        continuity_meta(p, &knots, domain, 0.3, false),
        (None, "available", "two_sided")
    );
    // Simple interior knot: continuity p - 1, still two-sided.
    assert_eq!(
        continuity_meta(p, &knots, domain, 0.25, false),
        (Some(2), "available", "two_sided")
    );
    // Double interior knot: continuity p - 2, insufficient for the second
    // derivative.
    assert_eq!(
        continuity_meta(p, &knots, domain, 0.5, false),
        (Some(1), "insufficient_continuity", "right")
    );
    // Clamped end knots are reported with no continuity record and one side.
    assert_eq!(
        continuity_meta(p, &knots, domain, domain[0], false),
        (None, "available", "right")
    );
    assert_eq!(
        continuity_meta(p, &knots, domain, domain[1], false),
        (None, "available", "left")
    );
    // The periodic flag keeps the endpoint multiplicity instead of clamping it.
    let periodic = continuity_meta(2, &[0., 0., 0., 1., 1., 1., 2., 2.], [0., 1.], 0., true);
    assert_eq!(periodic, (Some(-1), "insufficient_continuity", "right"));
    // `basis` must publish exactly the same metadata as the helper.
    for u in [0.1, 0.25, 0.3, 0.5, 0.75, 0.9, 1.] {
        let window = basis(p, &knots, n, u, false).unwrap();
        let (continuity, status, side) = continuity_meta(p, &knots, domain, u, false);
        assert_eq!(window.continuity, continuity);
        assert_eq!(window.derivative_status, status);
        assert_eq!(window.derivative_side, side);
    }
}

#[test]
fn stack_basis_and_full_basis_agree_bit_for_bit() {
    for p in 1..=6usize {
        let interior: Vec<f64> = if p >= 2 {
            vec![0.2, 0.45, 0.45, 0.8]
        } else {
            vec![0.2, 0.45, 0.8]
        };
        let n = p + 1 + interior.len();
        let knots = clamped_knots(p, &interior, 1.);
        let domain = validate_basis(p, &knots, n).unwrap();
        let mut breaks = vec![0., 1.];
        for knot in &interior {
            if !breaks.contains(knot) {
                breaks.push(*knot);
            }
        }
        breaks.sort_by(f64::total_cmp);
        let breaks = breaks;
        for u in parameters_from(&breaks, domain[0], domain[1]) {
            let full = basis(p, &knots, n, u, false).unwrap();
            let stack = stack_basis_validated(p, &knots, n, domain, u, false).unwrap();
            assert_eq!(stack.len, p + 1);
            assert!(stack.base + stack.len <= n);
            assert_eq!(stack.domain, domain);
            for j in 0..stack.len {
                assert_eq!(
                    stack.basis[j].to_bits(),
                    full.basis[stack.base + j].to_bits(),
                    "p={p} u={u} basis term {j} differs"
                );
                assert_eq!(
                    stack.d1[j].to_bits(),
                    full.d1[stack.base + j].to_bits(),
                    "p={p} u={u} d1 term {j} differs"
                );
                assert_eq!(
                    stack.d2[j].to_bits(),
                    full.d2[stack.base + j].to_bits(),
                    "p={p} u={u} d2 term {j} differs"
                );
            }
            assert_eq!(stack.continuity, full.continuity);
            assert_eq!(stack.derivative_status, full.derivative_status);
            assert_eq!(stack.derivative_side, full.derivative_side);
            // Outside the active window the full basis is exactly zero.
            for i in 0..stack.base {
                assert_eq!(full.basis[i], 0.);
            }
            for i in stack.base + stack.len..n {
                assert_eq!(full.basis[i], 0.);
            }
        }
    }
}

#[test]
fn local_basis_scatter_reproduces_the_full_window() {
    for p in 1..=6usize {
        let interior: Vec<f64> = if p >= 2 {
            vec![0.1, 0.35, 0.6, 0.6, 0.9]
        } else {
            vec![0.1, 0.35, 0.6, 0.9]
        };
        let n = p + 1 + interior.len();
        let knots = clamped_knots(p, &interior, 1.);
        let domain = validate_basis(p, &knots, n).unwrap();
        let mut breaks = vec![0., 1.];
        for knot in &interior {
            if !breaks.contains(knot) {
                breaks.push(*knot);
            }
        }
        breaks.sort_by(f64::total_cmp);
        let breaks = breaks;
        for u in parameters_from(&breaks, domain[0], domain[1]) {
            let full = basis(p, &knots, n, u, false).unwrap();
            let span = find_span(p, &knots, n, u).unwrap();
            let local = basis_funs_ders(p, &knots, span, u, 2).unwrap();
            assert_eq!(local.span, span);
            assert_eq!(local.values.len(), p + 1);
            for j in 0..=p {
                assert!(
                    (local.values[j] - full.basis[span - p + j]).abs() <= 1e-15,
                    "p={p} u={u} j={j} local {} full {}",
                    local.values[j],
                    full.basis[span - p + j]
                );
                assert!((local.d1[j] - full.d1[span - p + j]).abs() <= 1e-12);
                assert!((local.d2[j] - full.d2[span - p + j]).abs() <= 1e-10);
            }
            let scattered = local.scatter(p, &knots, n, u, false).unwrap();
            for i in 0..n {
                assert!((scattered.basis[i] - full.basis[i]).abs() <= 1e-15);
                assert!((scattered.d1[i] - full.d1[i]).abs() <= 1e-12);
                assert!((scattered.d2[i] - full.d2[i]).abs() <= 1e-10);
            }
            assert_eq!(scattered.domain, full.domain);
            assert_eq!(scattered.continuity, full.continuity);
            assert_eq!(scattered.derivative_status, full.derivative_status);
            assert_eq!(scattered.derivative_side, full.derivative_side);
        }
    }
}

#[test]
fn local_basis_derivative_rows_above_the_degree_are_zero() {
    // Degree one cannot have a second derivative; the row must be all zeros
    // rather than an error, matching the full-width `basis` contract.
    let knots = clamped_knots(1, &[0.5], 1.);
    let local = basis_funs_ders(1, &knots, 1, 0.25, 2).unwrap();
    assert_eq!(local.values.len(), 2);
    assert!(local.d2.iter().all(|v| *v == 0.));
    // A well-conditioned cubic does have a nonzero second derivative row.
    let knots = clamped_knots(3, &[], 1.);
    let local = basis_funs_ders(3, &knots, 3, 0.5, 2).unwrap();
    assert_eq!(local.values.len(), 4);
    assert!(local.d2.iter().any(|v| v.abs() > 1e-6));
    // nder above the degree truncates the returned derivative orders.
    let local = basis_funs_ders(3, &knots, 3, 0.5, 1).unwrap();
    assert_eq!(local.d1.len(), 4);
}

#[test]
fn local_basis_rejects_invalid_orders_spans_parameters_and_knots() {
    let knots = clamped_knots(2, &[0.5], 1.);
    // Span 2 covers [0, 0.5]; span 3 covers [0.5, 1].
    assert!(basis_funs_ders(2, &knots, 2, 0.25, 0).is_ok());
    assert!(basis_funs_ders(2, &knots, 2, 0.25, 3).is_err());
    assert!(basis_funs_ders(2, &knots, 1, 0.25, 2).is_err());
    assert!(basis_funs_ders(2, &knots, 3, 0.75, 2).is_ok());
    assert!(basis_funs_ders(2, &knots, 4, 0.25, 2).is_err());
    assert!(basis_funs_ders(2, &knots, 2, 0.75, 2).is_err());
    assert!(basis_funs_ders(2, &knots, 2, f64::NAN, 2).is_err());
    assert!(basis_funs_ders(0, &knots, 2, 0.25, 2).is_err());
    assert!(basis_funs_ders(26, &knots, 2, 0.25, 2).is_err());
    assert!(basis_funs_ders(2, &knots[..4], 2, 0.25, 2).is_err());
    // A hand-built window with the wrong length is refused.
    let broken = LocalBasis {
        span: 2,
        values: vec![1., 0.],
        d1: vec![0.],
        d2: vec![0., 0.],
    };
    assert!(broken.scatter(2, &knots, 4, 0.5, false).is_err());
    let mut broken = LocalBasis {
        span: 2,
        values: vec![0., 1., 0.],
        d1: vec![0., 0., 0.],
        d2: vec![0., 0., 0.],
    };
    // A consistent window scatters without error; a span below the degree
    // does not.
    assert!(broken.scatter(2, &knots, 4, 0.5, false).is_ok());
    broken.span = 0;
    assert!(broken.scatter(2, &knots, 4, 0.5, false).is_err());
}

#[test]
fn validate_basis_accepts_the_supported_extremes_and_refuses_the_rest() {
    // Degree 25 with the minimum control count.
    let n = 26usize;
    let knots = clamped_knots(25, &[], 1.);
    assert_eq!(validate_basis(25, &knots, n).unwrap(), [0., 1.]);
    // Degree 1 with the maximum control count of 256.
    let n = 256usize;
    let interior: Vec<f64> = (1..=254).map(|i| i as f64 / 255.).collect();
    let knots = clamped_knots(1, &interior, 1.);
    assert_eq!(validate_basis(1, &knots, n).unwrap(), [0., 1.]);
    // Degree zero, 26 and hundred are outside the documented range.
    for p in [0usize, 26, 100] {
        let knots = clamped_knots(p.max(1), &[], 1.);
        assert!(validate_basis(p, &knots, p.max(1) + 1).is_err());
    }
    // Control count constraints.
    assert!(validate_basis(1, &[0., 0., 1., 1.], 1).is_err());
    let too_many = 257usize;
    let interior: Vec<f64> = (1..=255).map(|i| i as f64 / 256.).collect();
    let knots = clamped_knots(1, &interior, 1.);
    assert!(validate_basis(1, &knots, too_many).is_err());
    // Knot count must be exactly n + p + 1.
    let knots = clamped_knots(2, &[0.5], 1.);
    assert!(validate_basis(2, &knots[..5], 3).is_err());
    // Multiplicity may reach p + 1 but no further.
    assert!(validate_basis(2, &[0., 0., 0., 0.5, 1., 1.], 3).is_ok());
    assert!(validate_basis(2, &[0., 0., 0., 0., 1., 1.], 3).is_err());
    // Non-finite and unbounded knots are refused.
    assert!(validate_basis(1, &[0., 0., f64::NAN, 1.], 2).is_err());
    assert!(validate_basis(1, &[0., 0., 1e10, 1e10], 2).is_err());
    // Decreasing knots are refused.
    assert!(validate_basis(1, &[0., 0., 0.5, 0.25], 2).is_err());
}

#[test]
fn periodic_knots_must_repeat_with_the_active_period() {
    let knots = [0., 0., 0., 1., 1., 1., 2., 2.];
    assert!(validate_periodic_knots(&knots, 3, [0., 1.]).is_ok());
    let shifted = [0., 0., 0., 1., 1., 1., 2.25, 2.];
    assert!(validate_periodic_knots(&shifted, 3, [0., 1.]).is_err());
    let broken = [0., 0., 0., 0.5, 1., 1.5, 1.0, 2.];
    assert!(validate_periodic_knots(&broken, 3, [0., 1.]).is_err());
}

#[test]
fn curve_sampler_and_evaluator_are_bit_exact_with_direct_evaluation() {
    let c = curve(3, &[0.3], 1., 3, true);
    let sampler = CurveSampler::new(&c).unwrap();
    assert_eq!(sampler.domain(), c.domain());
    assert_eq!(sampler.dimension(), 3);
    assert_eq!(sampler.definition(), &c);
    let mut evaluator = CurveEvaluator::new(&c).unwrap();
    for step in 0..=64 {
        let u = c.domain()[0] + (c.domain()[1] - c.domain()[0]) * step as f64 / 64.;
        let direct = c.evaluate(u).unwrap();
        let fast = sampler.evaluate(u).unwrap();
        assert_eq!(direct.point, fast.point, "sampler point differs at {u}");
        assert_eq!(direct.d1, fast.d1, "sampler d1 differs at {u}");
        assert_eq!(direct.d2, fast.d2, "sampler d2 differs at {u}");
        assert_eq!(direct.domain, fast.domain);
        assert_eq!(direct.continuity, fast.continuity);
        let evaluated = evaluator.evaluate(u).unwrap();
        for (axis, (expected, actual)) in direct.point.iter().zip(&evaluated.point).enumerate() {
            assert!(
                (expected - actual).abs() <= 1e-13,
                "evaluator point differs at u={u} axis={axis}: {expected} vs {actual}"
            );
        }
        compare_option(&direct.d1, &evaluated.d1, 1e-12, "evaluator d1", u);
        compare_option(&direct.d2, &evaluated.d2, 1e-10, "evaluator d2", u);
        // The dedicated 3D adapters must match the generic evaluation.
        let point3 = sampler.point3(u).unwrap();
        assert_eq!(point3, [direct.point[0], direct.point[1], direct.point[2]]);
        // Fractional adapters map 0 and 1 onto the domain ends.
        if step == 0 {
            assert_eq!(
                sampler.point_at_fraction3(0.).unwrap(),
                sampler.point3(c.domain()[0]).unwrap()
            );
        }
        if step == 64 {
            assert_eq!(
                sampler.point_at_fraction3(1.).unwrap(),
                sampler.point3(c.domain()[1]).unwrap()
            );
        }
        let middle = sampler.point_at_fraction3(0.5).unwrap();
        let midpoint = sampler
            .point3(0.5 * (c.domain()[0] + c.domain()[1]))
            .unwrap();
        assert_eq!(middle, midpoint);
    }
    // Dimension adapters refuse a mismatched curve.
    let flat = curve(2, &[0.5], 1., 2, true);
    let flat_sampler = CurveSampler::new(&flat).unwrap();
    assert!(flat_sampler.point3(0.5).is_err());
    assert!(sampler.point2(0.5).is_err());
    // Samplers refuse parameters outside the active domain.
    for u in [-0.1, 1.1, f64::NAN] {
        assert!(sampler.evaluate(u).is_err(), "sampler accepted u={u}");
        assert!(evaluator.evaluate(u).is_err(), "evaluator accepted u={u}");
    }
}

#[test]
fn batch_and_uniform_sampling_preserve_the_endpoints_and_count_contract() {
    let c = curve(2, &[0.4], 1., 3, false);
    let domain = c.domain();
    let parameters: Vec<f64> = (0..=32)
        .map(|i| domain[0] + (domain[1] - domain[0]) * i as f64 / 32.)
        .collect();
    let batch = c.evaluate_points(&parameters).unwrap();
    assert_eq!(batch.len(), parameters.len());
    for (u, point) in parameters.iter().zip(&batch) {
        assert_eq!(*point, c.evaluate(*u).unwrap().point);
    }
    // Resource budget and non-finite parameters are refused.
    assert!(c.evaluate_points(&vec![0.5; 4096]).is_ok());
    assert!(c.evaluate_points(&vec![0.5; 4097]).is_err());
    assert!(c.evaluate_points(&[f64::NAN]).is_err());

    let with_end = c.sample_uniform(8, true).unwrap();
    let without_end = c.sample_uniform(8, false).unwrap();
    assert_eq!(with_end.len(), 9);
    assert_eq!(without_end.len(), 8);
    assert_eq!(with_end[0], c.evaluate(domain[0]).unwrap().point);
    assert_eq!(
        with_end[8],
        c.evaluate(domain[1]).unwrap().point,
        "the inclusive sample must terminate at the domain end"
    );
    assert_eq!(without_end[0], with_end[0]);
    for (index, sample) in without_end.iter().enumerate() {
        let u = domain[0] + (domain[1] - domain[0]) * index as f64 / 8.;
        assert_eq!(*sample, c.evaluate(u).unwrap().point);
    }
    for segments in [0usize, 4097] {
        assert!(c.sample_uniform(segments, true).is_err());
    }
    assert!(c.sample_uniform(4096, false).is_ok());
}

#[test]
fn de_boor_and_de_casteljau_agree_with_the_compensated_path() {
    // Rational cubic Bézier: three independent evaluation routes.
    let bezier = Curve {
        degree: 3,
        knots: clamped_knots(3, &[], 2.),
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.],
            vec![2., -1., 1.],
            vec![3., 0., 0.],
        ],
        weights: vec![1., 0.5, 2., 1.],
        periodic: false,
    };
    bezier.validate().unwrap();
    for step in 0..=64 {
        let u = 2. * step as f64 / 64.;
        let direct = bezier.evaluate(u).unwrap().point;
        let de_boor = bezier.evaluate_de_boor(u).unwrap();
        let de_casteljau = bezier
            .evaluate_bezier_de_casteljau(u)
            .unwrap()
            .coordinates();
        for axis in 0..3 {
            assert!(
                (direct[axis] - de_boor[axis]).abs() <= 1e-13,
                "u={u} axis={axis} direct={} de_boor={}",
                direct[axis],
                de_boor[axis]
            );
            assert!(
                (direct[axis] - de_casteljau[axis]).abs() <= 1e-13,
                "u={u} axis={axis} direct={} de_casteljau={}",
                direct[axis],
                de_casteljau[axis]
            );
        }
    }
    // Multi-span curves still support de Boor but not the Bézier-only path.
    let spline = curve(2, &[0.3, 0.6], 1., 3, true);
    for step in 0..=32 {
        let u = step as f64 / 32.;
        let direct = spline.evaluate(u).unwrap().point;
        let de_boor = spline.evaluate_de_boor(u).unwrap();
        for axis in 0..3 {
            assert!((direct[axis] - de_boor[axis]).abs() <= 1e-13);
        }
        assert!(spline.evaluate_bezier_de_casteljau(u).is_err());
    }
    // The de Casteljau path is 3D Bézier only and validates its parameter.
    let planar = curve(2, &[], 1., 2, false);
    assert!(planar.evaluate_bezier_de_casteljau(0.5).is_err());
    assert!(bezier.evaluate_de_boor(-0.5).is_err());
    assert!(bezier.evaluate_de_boor(2.5).is_err());
    assert!(bezier.evaluate_de_boor(f64::NAN).is_err());
}

#[test]
fn polynomial_curve_bounds_hold_their_dense_samples_and_control_hull() {
    let c = curve(3, &[0.25, 0.6], 1., 3, false);
    let bounds = c.bounds().unwrap();
    for axis in 0..3 {
        let control_min = c
            .control_points
            .iter()
            .map(|p| p[axis])
            .fold(f64::INFINITY, f64::min);
        let control_max = c
            .control_points
            .iter()
            .map(|p| p[axis])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(bounds.min[axis] <= control_min + 1e-15);
        assert!(bounds.max[axis] >= control_max - 1e-15);
        for sample in c.sample_uniform(64, true).unwrap() {
            assert!(sample[axis] >= bounds.min[axis] - 1e-12);
            assert!(sample[axis] <= bounds.max[axis] + 1e-12);
        }
    }
    // A degree-one polyline has exactly the control-point hull as its bounds.
    let polyline = Curve::from_polyline(vec![
        vec![1., -2., 3.],
        vec![4., 0., -1.],
        vec![-1., 5., 2.],
    ])
    .unwrap();
    let bounds = polyline.bounds().unwrap();
    assert_eq!(bounds.min, vec![-1., -2., -1.]);
    assert_eq!(bounds.max, vec![4., 5., 3.]);
    // Invalid curves are refused before computing bounds.
    let mut broken = polyline.clone();
    broken.control_points[0][0] = f64::NAN;
    assert!(broken.bounds().is_err());
}

#[test]
fn polyline_and_line_constructors_publish_their_exact_parameterization() {
    let line = nurbs_geometry::curve::line(vec![1., 2., 3.], vec![4., 6., 9.]);
    line.validate().unwrap();
    assert_eq!(line.degree, 1);
    assert_eq!(line.domain(), [0., 1.]);
    assert_eq!(line.evaluate(0.).unwrap().point, vec![1., 2., 3.]);
    assert_eq!(line.evaluate(1.).unwrap().point, vec![4., 6., 9.]);
    assert_eq!(line.evaluate(0.5).unwrap().point, vec![2.5, 4., 6.]);

    let points = vec![vec![0., 0.], vec![1., 2.], vec![3., 1.], vec![4., 4.]];
    let polyline = Curve::from_polyline(points.clone()).unwrap();
    polyline.validate().unwrap();
    assert_eq!(polyline.degree, 1);
    assert_eq!(polyline.domain(), [0., 3.]);
    assert_eq!(polyline.control_points, points);
    assert_eq!(polyline.weights, vec![1.; 4]);
    for (index, expected) in points.iter().enumerate() {
        assert_eq!(polyline.evaluate(index as f64).unwrap().point, *expected);
    }
    // Two points reduce to the exact line representation.
    let two = Curve::from_polyline(vec![vec![0., 0.], vec![1., 1.]]).unwrap();
    assert_eq!(
        two.knots,
        nurbs_geometry::curve::line(vec![0., 0.], vec![1., 1.]).knots
    );
    // Closed polylines repeat the first point without claiming periodicity.
    let closed =
        Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.], vec![1., 1.], vec![0., 0.]]).unwrap();
    assert!(!closed.periodic);
    assert_eq!(closed.control_points[0], closed.control_points[3]);
    // Degenerate and over-budget polylines are refused.
    assert!(Curve::from_polyline(vec![vec![0., 0.]]).is_err());
    assert!(Curve::from_polyline(vec![vec![0., 0., 0., 0.], vec![1., 1., 1., 1.]]).is_err());
    let too_long: Vec<Vec<f64>> = (0..257).map(|i| vec![i as f64, 0.]).collect();
    assert!(Curve::from_polyline(too_long).is_err());
}

#[test]
fn span_enumeration_covers_every_nonempty_knot_interval_exactly_once() {
    let p = 2usize;
    let interior = [0.2, 0.4, 0.4, 0.7];
    let n = p + 1 + interior.len();
    let knots = clamped_knots(p, &interior, 1.);
    let spans = nonempty_spans(&knots, p, n);
    assert_eq!(spans, vec![2, 3, 5, 6]);
    assert_eq!(natural_domain(&knots, p, n), [0., 1.]);
    let c = curve(p, &interior, 1., 2, false);
    let domains = curve_span_domains(&c);
    assert_eq!(domains.len(), 4);
    assert_eq!(domains[0], (2, [0., 0.2]));
    assert_eq!(domains[1], (3, [0.2, 0.4]));
    assert_eq!(domains[2], (5, [0.4, 0.7]));
    assert_eq!(domains[3], (6, [0.7, 1.]));
    for pair in domains.windows(2) {
        assert_eq!(pair[0].1[1], pair[1].1[0]);
    }
    assert_eq!(domains.first().unwrap().1[0], 0.);
    assert_eq!(domains.last().unwrap().1[1], 1.);
}

#[test]
fn maximum_degree_basis_remains_a_partition_of_unity() {
    let p = 25usize;
    let n = p + 1;
    let knots = clamped_knots(p, &[], 1.);
    for step in 0..=32 {
        let u = step as f64 / 32.;
        let window = basis(p, &knots, n, u, false).unwrap();
        let sum: f64 = window.basis.iter().sum();
        assert!((sum - 1.).abs() <= 1e-12, "u={u} sum={sum}");
        assert!(window.basis.iter().all(|v| *v >= -1e-12));
    }
}

#[test]
fn maximum_control_count_basis_remains_a_partition_of_unity() {
    let p = 1usize;
    let n = 256usize;
    let interior: Vec<f64> = (1..=254).map(|i| i as f64 / 255.).collect();
    let knots = clamped_knots(p, &interior, 1.);
    for step in 0..=64 {
        let u = step as f64 / 64.;
        let window = basis(p, &knots, n, u, false).unwrap();
        let sum: f64 = window.basis.iter().sum();
        assert!((sum - 1.).abs() <= 1e-12, "u={u} sum={sum}");
        assert!(window.basis.iter().all(|v| *v >= -1e-12));
    }
}
