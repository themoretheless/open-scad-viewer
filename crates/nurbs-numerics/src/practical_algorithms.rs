//! Small, production-oriented numerical algorithms with explicit finite-input and
//! finite-budget policies. Sampling error estimates and convergence diagnostics are
//! deliberately distinguished from mathematical certificates.
use crate::compensated::{compensated_dot3, dot2, two_sum, CompensatedValue};
use crate::distance_bounds::Interval;
use crate::{check, numeric, Result};

const MAX_SAMPLES: usize = 1 << 20;

fn finite_slice(values: &[f64], name: &str) -> Result<()> {
    numeric(
        values.iter().all(|v| v.is_finite()),
        &format!("{name} must contain only finite values"),
    )
}

fn upward(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x.next_up()
    }
}

fn sum_error_bound(value: f64, abs_sum: f64, n: usize) -> Result<f64> {
    let nu = n as f64 * f64::EPSILON;
    numeric(nu < 1.0, "Reduction is too long for its error bound")?;
    let bound = upward(upward(nu / (1.0 - nu) * abs_sum) + f64::EPSILON * value.abs());
    numeric(bound.is_finite(), "Reduction error bound overflowed")?;
    Ok(bound)
}

/// Neumaier-compensated sum with a conservative standard floating-point error bound.
/// Empty input has the conventional exact sum zero.
pub fn compensated_sum(values: &[f64]) -> Result<CompensatedValue> {
    check(values.len() <= MAX_SAMPLES, "Sum exceeds the sample budget")?;
    finite_slice(values, "Sum input")?;
    let mut sum = 0.0;
    let mut correction = 0.0;
    let mut abs_sum = 0.0;
    for &v in values {
        let (next, error) = two_sum(sum, v);
        correction += error;
        sum = next;
        abs_sum += v.abs();
    }
    let value = sum + correction;
    numeric(value.is_finite() && abs_sum.is_finite(), "Sum overflowed")?;
    Ok(CompensatedValue::new(
        value,
        sum_error_bound(value, abs_sum, values.len())?,
    ))
}

fn pairwise(values: &[f64]) -> f64 {
    match values.len() {
        0 => 0.0,
        1 => values[0],
        n => {
            let (left, right) = values.split_at(n / 2);
            pairwise(left) + pairwise(right)
        }
    }
}

/// Deterministic balanced-tree reduction, independent of chunking or thread scheduling.
pub fn deterministic_pairwise_sum(values: &[f64]) -> Result<CompensatedValue> {
    check(
        values.len() <= MAX_SAMPLES,
        "Pairwise sum exceeds the sample budget",
    )?;
    finite_slice(values, "Pairwise sum input")?;
    let value = pairwise(values);
    let abs_sum = values.iter().map(|v| v.abs()).sum::<f64>();
    numeric(
        value.is_finite() && abs_sum.is_finite(),
        "Pairwise sum overflowed",
    )?;
    // The loose linear-depth bound also covers every balanced-tree evaluation.
    Ok(CompensatedValue::new(
        value,
        sum_error_bound(value, abs_sum, values.len())?,
    ))
}

/// Euclidean norm using scaling, avoiding avoidable overflow and underflow.
pub fn stable_norm2(values: &[f64]) -> Result<f64> {
    finite_slice(values, "Norm input")?;
    let mut scale = 0.0;
    let mut ssq = 1.0;
    for &v in values {
        let a = v.abs();
        if a != 0.0 {
            if scale < a {
                let r = scale / a;
                ssq = 1.0 + ssq * r * r;
                scale = a;
            } else {
                let r = a / scale;
                ssq += r * r;
            }
        }
    }
    let norm = if scale == 0.0 {
        0.0
    } else {
        scale * ssq.sqrt()
    };
    numeric(norm.is_finite(), "Norm exceeds the finite range")?;
    Ok(norm)
}

/// Population and sample moments from one Welford pass. Sample variance is `None`
/// for fewer than two observations; population variance is always returned.
pub fn online_moments(values: &[f64]) -> Result<MomentReport> {
    finite_slice(values, "Moment input")?;
    let mut mean = 0.0;
    let mut m2 = 0.0;
    for (i, &x) in values.iter().enumerate() {
        let delta = x - mean;
        mean += delta / (i + 1) as f64;
        m2 += delta * (x - mean);
        numeric(
            mean.is_finite() && m2.is_finite(),
            "Moment accumulation overflowed",
        )?;
    }
    let population_variance = if values.is_empty() {
        0.0
    } else {
        (m2 / values.len() as f64).max(0.0)
    };
    Ok(MomentReport {
        count: values.len(),
        mean,
        population_variance,
        sample_variance: (values.len() >= 2).then(|| (m2 / (values.len() - 1) as f64).max(0.0)),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MomentReport {
    pub count: usize,
    pub mean: f64,
    pub population_variance: f64,
    pub sample_variance: Option<f64>,
}

/// Classical scalar-product condition estimate `sum(|x_i y_i|) / |dot(x,y)|`.
/// A zero exact-enough dot returns infinity rather than a misleading finite ratio.
pub fn dot_condition_estimate(x: &[f64], y: &[f64]) -> Result<f64> {
    let dot = dot2(x, y)?;
    let numerator = dot2(
        &x.iter().map(|v| v.abs()).collect::<Vec<_>>(),
        &y.iter().map(|v| v.abs()).collect::<Vec<_>>(),
    )?
    .value;
    if dot.value == 0.0 {
        Ok(f64::INFINITY)
    } else {
        Ok(numerator / dot.value.abs())
    }
}

fn backward_error(a: &[Vec<f64>], x: &[f64], b: &[f64]) -> Result<f64> {
    check(
        a.len() == b.len() && a.iter().all(|row| row.len() == x.len()),
        "Backward-error dimensions must agree",
    )?;
    finite_slice(&a.iter().flatten().copied().collect::<Vec<_>>(), "Matrix")?;
    finite_slice(b, "Right-hand side")?;
    let scale = a
        .iter()
        .flatten()
        .chain(b)
        .fold(0.0_f64, |s, v| s.max(v.abs()));
    if scale == 0.0 {
        return Ok(0.0);
    }
    let scaled_a = a
        .iter()
        .map(|row| row.iter().map(|v| v / scale).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let scaled_b = b.iter().map(|v| v / scale).collect::<Vec<_>>();
    let mut residual_norm: f64 = 0.0;
    let mut matrix_norm: f64 = 0.0;
    for (row, &rhs) in scaled_a.iter().zip(&scaled_b) {
        let ax = dot2(row, x)?.value;
        residual_norm = residual_norm.max((rhs - ax).abs());
        matrix_norm = matrix_norm.max(row.iter().map(|v| v.abs()).sum::<f64>());
    }
    let denominator = matrix_norm * stable_norm2(x)? + stable_norm2(&scaled_b)?;
    Ok(if denominator == 0.0 {
        0.0
    } else {
        residual_norm / denominator
    })
}

/// A dense solution plus its component-scale-free normwise backward residual.
#[derive(Clone, Debug, PartialEq)]
pub struct SmallLinearSolution {
    pub x: Vec<f64>,
    pub normalized_backward_error: f64,
    pub pivot_ratio: f64,
}

fn solve_scaled(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Result<SmallLinearSolution> {
    let n = b.len();
    check(
        n > 0 && a.len() == n && a.iter().all(|r| r.len() == n),
        "Linear system must be nonempty and square",
    )?;
    finite_slice(&b, "Right-hand side")?;
    finite_slice(&a.iter().flatten().copied().collect::<Vec<_>>(), "Matrix")?;
    let original_a = a.clone();
    let original_b = b.clone();
    let scale = a.iter().flatten().fold(0.0_f64, |s, v| s.max(v.abs()));
    numeric(scale > 0.0, "Cannot solve a zero matrix")?;
    for row in &mut a {
        for v in row {
            *v /= scale;
        }
    }
    for v in &mut b {
        *v /= scale;
    }
    let mut smallest_pivot = f64::INFINITY;
    let mut largest_pivot = 0.0_f64;
    for k in 0..n {
        let pivot = (k..n).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()));
        let pivot = pivot.unwrap_or(k);
        numeric(
            a[pivot][k] != 0.0,
            "Matrix is singular to working precision",
        )?;
        a.swap(k, pivot);
        b.swap(k, pivot);
        largest_pivot = largest_pivot.max(a[k][k].abs());
        smallest_pivot = smallest_pivot.min(a[k][k].abs());
        for i in k + 1..n {
            let factor = a[i][k] / a[k][k];
            a[i][k] = 0.0;
            for j in k + 1..n {
                a[i][j] -= factor * a[k][j];
            }
            b[i] -= factor * b[k];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut value = b[i];
        for j in i + 1..n {
            value -= a[i][j] * x[j];
        }
        x[i] = value / a[i][i];
    }
    finite_slice(&x, "Linear solution")?;
    Ok(SmallLinearSolution {
        normalized_backward_error: backward_error(&original_a, &x, &original_b)?,
        pivot_ratio: smallest_pivot / largest_pivot,
        x,
    })
}

/// Scaled, partially pivoted 2×2 solve with a measured normalized backward error.
pub fn solve_2x2_scaled(a: [[f64; 2]; 2], b: [f64; 2]) -> Result<SmallLinearSolution> {
    solve_scaled(vec![a[0].to_vec(), a[1].to_vec()], b.to_vec())
}

/// Scaled, partially pivoted 3×3 solve with a measured normalized backward error.
pub fn solve_3x3_scaled(a: [[f64; 3]; 3], b: [f64; 3]) -> Result<SmallLinearSolution> {
    solve_scaled(a.iter().map(|r| r.to_vec()).collect(), b.to_vec())
}

/// 2×2 residual/backward-error diagnostic for a candidate solution (not a solve).
pub fn backward_error_2x2(a: [[f64; 2]; 2], x: [f64; 2], b: [f64; 2]) -> Result<f64> {
    finite_slice(&x, "Candidate solution")?;
    backward_error(&[a[0].to_vec(), a[1].to_vec()], &x, &b)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinePlaneHit {
    Unique {
        parameter: f64,
        point: [f64; 3],
        normalized_residual: f64,
    },
    Parallel,
    Contained,
    Degenerate,
}

/// Numerical line/plane intersection. Nearly parallel directions are rejected using
/// `angular_tolerance`; exact predicates remain available in `cad-predicates`.
pub fn line_plane_intersection_with_residual(
    origin: [f64; 3],
    direction: [f64; 3],
    plane_point: [f64; 3],
    normal: [f64; 3],
    angular_tolerance: f64,
) -> Result<LinePlaneHit> {
    finite_slice(&origin, "Line origin")?;
    finite_slice(&direction, "Line direction")?;
    finite_slice(&plane_point, "Plane point")?;
    finite_slice(&normal, "Plane normal")?;
    check(
        angular_tolerance.is_finite() && angular_tolerance >= 0.0,
        "Angular tolerance must be finite and nonnegative",
    )?;
    let dn = stable_norm2(&direction)?;
    let nn = stable_norm2(&normal)?;
    if dn == 0.0 || nn == 0.0 {
        return Ok(LinePlaneHit::Degenerate);
    }
    let denominator = compensated_dot3(direction, normal);
    let offset = std::array::from_fn(|i| plane_point[i] - origin[i]);
    let numerator = compensated_dot3(offset, normal);
    if denominator.abs() <= angular_tolerance * dn * nn {
        return Ok(if numerator == 0.0 {
            LinePlaneHit::Contained
        } else {
            LinePlaneHit::Parallel
        });
    }
    let parameter = numerator / denominator;
    let point = std::array::from_fn(|i| origin[i] + parameter * direction[i]);
    finite_slice(&point, "Intersection")?;
    let plane_residual =
        compensated_dot3(std::array::from_fn(|i| point[i] - plane_point[i]), normal);
    Ok(LinePlaneHit::Unique {
        parameter,
        point,
        normalized_residual: plane_residual.abs() / nn,
    })
}

/// Signed point-to-plane distance with stable normalization of the plane normal.
pub fn point_plane_signed_distance(
    point: [f64; 3],
    plane_point: [f64; 3],
    normal: [f64; 3],
) -> Result<f64> {
    finite_slice(&point, "Point")?;
    finite_slice(&plane_point, "Plane point")?;
    finite_slice(&normal, "Plane normal")?;
    let norm = stable_norm2(&normal)?;
    numeric(norm > 0.0, "Plane normal must be nonzero")?;
    Ok(compensated_dot3(std::array::from_fn(|i| point[i] - plane_point[i]), normal) / norm)
}

/// Tight hull of finite scalar observations. Unlike an interval-arithmetic result,
/// this bounds only the supplied observations.
pub fn interval_hull(values: &[f64]) -> Result<Interval> {
    check(!values.is_empty(), "Interval hull needs at least one value")?;
    finite_slice(values, "Interval hull")?;
    Interval::new(
        values.iter().copied().fold(f64::INFINITY, f64::min),
        values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    )
}

/// Outward interval Horner evaluation for ascending-power coefficients.
pub fn interval_polynomial(coefficients: &[f64], x: Interval) -> Result<Interval> {
    check(
        !coefficients.is_empty(),
        "Interval polynomial needs coefficients",
    )?;
    finite_slice(coefficients, "Polynomial coefficients")?;
    let mut result = Interval::point(coefficients[coefficients.len() - 1]);
    for &c in coefficients[..coefficients.len() - 1].iter().rev() {
        result = result.mul(x)?.add(Interval::point(c))?;
    }
    Ok(result)
}

/// Outward enclosure of `slope * x + intercept` over an interval.
pub fn interval_affine_map(x: Interval, slope: f64, intercept: f64) -> Result<Interval> {
    check(
        slope.is_finite() && intercept.is_finite(),
        "Affine coefficients must be finite",
    )?;
    Interval::point(slope)
        .mul(x)?
        .add(Interval::point(intercept))
}

/// Rigorous lower/upper enclosure of the Euclidean norm over an interval box.
pub fn interval_norm2_enclosure(box_: &[Interval]) -> Result<(f64, f64)> {
    let mut squared = Interval::point(0.0);
    for &x in box_ {
        squared = squared.add(x.mul(x)?)?;
    }
    Ok((
        squared.lo.max(0.0).sqrt().next_down().max(0.0),
        squared.hi.sqrt().next_up(),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadratureReport {
    pub value: f64,
    /// Heuristic local-Simpson discrepancy, not a certificate for arbitrary callbacks.
    pub error_estimate: f64,
    pub evaluations: usize,
    pub max_depth_reached: usize,
    pub converged: bool,
}

/// Adaptive Simpson integration with per-panel tolerances and hard evaluation/depth
/// budgets. Exhaustion returns the best finite estimate with `converged == false`.
pub fn adaptive_simpson_quadrature(
    mut f: impl FnMut(f64) -> Result<f64>,
    lo: f64,
    hi: f64,
    tolerance: f64,
    max_depth: usize,
    max_evaluations: usize,
) -> Result<QuadratureReport> {
    check(
        lo.is_finite() && hi.is_finite() && lo < hi,
        "Quadrature domain must be finite and increasing",
    )?;
    check(
        tolerance.is_finite() && tolerance > 0.0,
        "Quadrature tolerance must be positive and finite",
    )?;
    check(
        max_depth <= 64 && max_evaluations >= 3,
        "Quadrature budgets are too small or too deep",
    )?;
    let evaluated = |x: f64, f: &mut dyn FnMut(f64) -> Result<f64>| -> Result<f64> {
        let y = f(x)?;
        numeric(y.is_finite(), "Quadrature callback returned NaN or Inf")?;
        Ok(y)
    };
    let fa = evaluated(lo, &mut f)?;
    let fb = evaluated(hi, &mut f)?;
    let mid = 0.5 * lo + 0.5 * hi;
    let fm = evaluated(mid, &mut f)?;
    let whole = (hi - lo) * (fa + 4.0 * fm + fb) / 6.0;
    let mut report = QuadratureReport {
        value: whole,
        error_estimate: 0.0,
        evaluations: 3,
        max_depth_reached: 0,
        converged: true,
    };
    let mut stack = vec![(lo, hi, fa, fm, fb, whole, tolerance, 0usize)];
    let mut accepted = Vec::new();
    while let Some((a, b, ya, ym, yb, coarse, tol, depth)) = stack.pop() {
        let m = 0.5 * a + 0.5 * b;
        let left_mid = 0.5 * a + 0.5 * m;
        let right_mid = 0.5 * m + 0.5 * b;
        if report.evaluations + 2 > max_evaluations {
            report.converged = false;
            // Preserve every unrefined panel in the partial integral. Its tolerance
            // is a conservative diagnostic placeholder, not an accuracy certificate.
            accepted.push((coarse, tol));
            continue;
        }
        let yl = evaluated(left_mid, &mut f)?;
        let yr = evaluated(right_mid, &mut f)?;
        report.evaluations += 2;
        report.max_depth_reached = report.max_depth_reached.max(depth + 1);
        let left = (m - a) * (ya + 4.0 * yl + ym) / 6.0;
        let right = (b - m) * (ym + 4.0 * yr + yb) / 6.0;
        let fine = left + right;
        numeric(fine.is_finite(), "Quadrature accumulation overflowed")?;
        let difference = fine - coarse;
        if difference.abs() <= 15.0 * tol {
            accepted.push((fine + difference / 15.0, difference.abs() / 15.0));
        } else if depth >= max_depth || m == a || m == b {
            accepted.push((fine + difference / 15.0, difference.abs() / 15.0));
            report.converged = false;
        } else {
            stack.push((m, b, ym, yr, yb, right, 0.5 * tol, depth + 1));
            stack.push((a, m, ya, yl, ym, left, 0.5 * tol, depth + 1));
        }
    }
    // Fixed acceptance order, independent of stack traversal details.
    accepted.sort_by(|a, b| a.0.total_cmp(&b.0));
    report.value =
        deterministic_pairwise_sum(&accepted.iter().map(|v| v.0).collect::<Vec<_>>())?.value;
    report.error_estimate =
        deterministic_pairwise_sum(&accepted.iter().map(|v| v.1).collect::<Vec<_>>())?.value;
    Ok(report)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledExtrema {
    pub minimum: f64,
    pub maximum: f64,
    pub minimum_at: f64,
    pub maximum_at: f64,
    pub samples: usize,
    pub max_sample_spacing: f64,
}

/// Extrema over a deterministic uniform grid including both endpoints. These are
/// observed extrema only; no global extremum claim is made without extra regularity.
pub fn deterministic_sampled_extrema(
    mut f: impl FnMut(f64) -> Result<f64>,
    lo: f64,
    hi: f64,
    samples: usize,
) -> Result<SampledExtrema> {
    check(
        lo.is_finite() && hi.is_finite() && lo <= hi,
        "Extrema domain must be finite and ordered",
    )?;
    check(
        (2..=MAX_SAMPLES).contains(&samples),
        "Extrema needs 2..=2^20 samples",
    )?;
    let mut result = SampledExtrema {
        minimum: f64::INFINITY,
        maximum: f64::NEG_INFINITY,
        minimum_at: lo,
        maximum_at: lo,
        samples,
        max_sample_spacing: (hi - lo) / (samples - 1) as f64,
    };
    for i in 0..samples {
        // The endpoint formula avoids accumulated drift and evaluates both boundaries exactly.
        let x = if i == samples - 1 {
            hi
        } else {
            lo + (hi - lo) * (i as f64 / (samples - 1) as f64)
        };
        let y = f(x)?;
        numeric(y.is_finite(), "Extrema callback returned NaN or Inf")?;
        if y < result.minimum {
            result.minimum = y;
            result.minimum_at = x;
        }
        // Strict comparisons make ties select the first sample deterministically.
        if y > result.maximum {
            result.maximum = y;
            result.maximum_at = x;
        }
    }
    Ok(result)
}

/// Global range enclosure from uniform samples and a supplied Lipschitz constant.
/// The mathematical bound is valid only when that constant actually bounds `|f'|`
/// (or the appropriate difference quotient) throughout the domain.
pub fn lipschitz_sampled_bounds(
    mut f: impl FnMut(f64) -> Result<f64>,
    lo: f64,
    hi: f64,
    samples: usize,
    lipschitz: f64,
) -> Result<Interval> {
    check(
        lipschitz.is_finite() && lipschitz >= 0.0,
        "Lipschitz constant must be finite and nonnegative",
    )?;
    let observed = deterministic_sampled_extrema(&mut f, lo, hi, samples)?;
    let margin = lipschitz * observed.max_sample_spacing * 0.5;
    Interval::new(
        (observed.minimum - margin).next_down(),
        (observed.maximum + margin).next_up(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BracketKind {
    SignChange,
    ExactZero,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarBracket {
    pub lo: f64,
    pub hi: f64,
    pub f_lo: f64,
    pub f_hi: f64,
    pub kind: BracketKind,
}

/// Scan a uniform grid for sign changes and exact sampled zeros. Even-multiplicity
/// roots and roots between same-sign samples are intentionally not claimed to be found.
pub fn scan_sign_change_brackets(
    mut f: impl FnMut(f64) -> Result<f64>,
    lo: f64,
    hi: f64,
    intervals: usize,
) -> Result<Vec<ScalarBracket>> {
    check(
        lo.is_finite() && hi.is_finite() && lo < hi,
        "Scan domain must be finite and increasing",
    )?;
    check(
        (1..=MAX_SAMPLES).contains(&intervals),
        "Scan interval count exceeds its budget",
    )?;
    let mut result = Vec::new();
    let mut previous_x = lo;
    let mut previous_y = f(lo)?;
    numeric(previous_y.is_finite(), "Scan callback returned NaN or Inf")?;
    if previous_y == 0.0 {
        result.push(ScalarBracket {
            lo,
            hi: lo,
            f_lo: 0.0,
            f_hi: 0.0,
            kind: BracketKind::ExactZero,
        });
    }
    for i in 1..=intervals {
        let x = if i == intervals {
            hi
        } else {
            lo + (hi - lo) * (i as f64 / intervals as f64)
        };
        let y = f(x)?;
        numeric(y.is_finite(), "Scan callback returned NaN or Inf")?;
        if y == 0.0 {
            result.push(ScalarBracket {
                lo: x,
                hi: x,
                f_lo: 0.0,
                f_hi: 0.0,
                kind: BracketKind::ExactZero,
            });
        } else if previous_y != 0.0 && previous_y.signum() != y.signum() {
            result.push(ScalarBracket {
                lo: previous_x,
                hi: x,
                f_lo: previous_y,
                f_hi: y,
                kind: BracketKind::SignChange,
            });
        }
        previous_x = x;
        previous_y = y;
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IterationStatus {
    Converged,
    BudgetExhausted,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BracketRefinement {
    pub root_estimate: f64,
    pub bracket: ScalarBracket,
    pub iterations: usize,
    pub status: IterationStatus,
}

/// Bisection retaining a valid sign-changing bracket. Exhaustion returns the final
/// enclosure rather than discarding a useful partial result.
pub fn bisection_refine(
    mut f: impl FnMut(f64) -> Result<f64>,
    mut bracket: ScalarBracket,
    x_tolerance: f64,
    max_iterations: usize,
) -> Result<BracketRefinement> {
    check(
        bracket.lo.is_finite() && bracket.hi.is_finite() && bracket.lo <= bracket.hi,
        "Bisection bracket must be finite and ordered",
    )?;
    check(
        bracket.f_lo.is_finite() && bracket.f_hi.is_finite() && bracket.f_lo * bracket.f_hi <= 0.0,
        "Bisection requires a sign-changing bracket",
    )?;
    check(
        x_tolerance.is_finite() && x_tolerance > 0.0 && max_iterations > 0,
        "Bisection tolerance and budget must be positive",
    )?;
    for iteration in 0..=max_iterations {
        if bracket.hi - bracket.lo <= x_tolerance || bracket.f_lo == 0.0 || bracket.f_hi == 0.0 {
            let root_estimate = if bracket.f_lo == 0.0 {
                bracket.lo
            } else if bracket.f_hi == 0.0 {
                bracket.hi
            } else {
                0.5 * bracket.lo + 0.5 * bracket.hi
            };
            return Ok(BracketRefinement {
                root_estimate,
                bracket,
                iterations: iteration,
                status: IterationStatus::Converged,
            });
        }
        if iteration == max_iterations {
            break;
        }
        let mid = 0.5 * bracket.lo + 0.5 * bracket.hi;
        if mid == bracket.lo || mid == bracket.hi {
            break;
        }
        let value = f(mid)?;
        numeric(value.is_finite(), "Bisection callback returned NaN or Inf")?;
        if value == 0.0 {
            bracket = ScalarBracket {
                lo: mid,
                hi: mid,
                f_lo: 0.0,
                f_hi: 0.0,
                kind: BracketKind::ExactZero,
            };
        } else if bracket.f_lo.signum() != value.signum() {
            bracket.hi = mid;
            bracket.f_hi = value;
        } else {
            bracket.lo = mid;
            bracket.f_lo = value;
        }
    }
    Ok(BracketRefinement {
        root_estimate: 0.5 * bracket.lo + 0.5 * bracket.hi,
        bracket,
        iterations: max_iterations,
        status: IterationStatus::BudgetExhausted,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NewtonRefinement {
    pub root_estimate: f64,
    pub bracket: ScalarBracket,
    pub iterations: usize,
    pub safeguarded_steps: usize,
    pub status: IterationStatus,
}

/// Bracketed Newton iteration: non-finite/zero derivatives and out-of-bracket steps
/// fall back to bisection, so the sign-changing enclosure is never abandoned.
pub fn safeguarded_newton_refine(
    mut f: impl FnMut(f64) -> Result<(f64, f64)>,
    mut bracket: ScalarBracket,
    x_tolerance: f64,
    max_iterations: usize,
) -> Result<NewtonRefinement> {
    check(
        bracket.lo < bracket.hi
            && bracket.f_lo.is_finite()
            && bracket.f_hi.is_finite()
            && bracket.f_lo * bracket.f_hi <= 0.0,
        "Newton requires a nonzero-width sign-changing bracket",
    )?;
    check(
        x_tolerance.is_finite() && x_tolerance > 0.0 && max_iterations > 0,
        "Newton tolerance and budget must be positive",
    )?;
    let mut x = 0.5 * bracket.lo + 0.5 * bracket.hi;
    let mut safeguards = 0;
    for iteration in 0..max_iterations {
        if bracket.hi - bracket.lo <= x_tolerance {
            return Ok(NewtonRefinement {
                root_estimate: x,
                bracket,
                iterations: iteration,
                safeguarded_steps: safeguards,
                status: IterationStatus::Converged,
            });
        }
        let (value, derivative) = f(x)?;
        numeric(
            value.is_finite(),
            "Newton callback returned a non-finite residual",
        )?;
        if value == 0.0 {
            let exact = ScalarBracket {
                lo: x,
                hi: x,
                f_lo: 0.0,
                f_hi: 0.0,
                kind: BracketKind::ExactZero,
            };
            return Ok(NewtonRefinement {
                root_estimate: x,
                bracket: exact,
                iterations: iteration,
                safeguarded_steps: safeguards,
                status: IterationStatus::Converged,
            });
        }
        let proposal = x - value / derivative;
        let next = if derivative.is_finite()
            && derivative != 0.0
            && proposal.is_finite()
            && proposal > bracket.lo
            && proposal < bracket.hi
        {
            proposal
        } else {
            safeguards += 1;
            0.5 * bracket.lo + 0.5 * bracket.hi
        };
        if bracket.f_lo.signum() != value.signum() {
            bracket.hi = x;
            bracket.f_hi = value;
        } else {
            bracket.lo = x;
            bracket.f_lo = value;
        }
        if next <= bracket.lo || next >= bracket.hi {
            safeguards += 1;
            x = 0.5 * bracket.lo + 0.5 * bracket.hi;
        } else {
            x = next;
        }
    }
    Ok(NewtonRefinement {
        root_estimate: x,
        bracket,
        iterations: max_iterations,
        safeguarded_steps: safeguards,
        status: if bracket.hi - bracket.lo <= x_tolerance {
            IterationStatus::Converged
        } else {
            IterationStatus::BudgetExhausted
        },
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidualTrend {
    InsufficientData,
    Converged,
    Progressing,
    Stagnating,
    Diverging,
}

/// Diagnose a residual history using relative recent contraction. This is descriptive
/// diagnostics, not a proof of local or global nonlinear-solver convergence.
pub fn diagnose_residual_history(
    history: &[f64],
    target: f64,
    stagnation_tolerance: f64,
) -> Result<ResidualTrend> {
    finite_slice(history, "Residual history")?;
    numeric(
        history.iter().all(|v| *v >= 0.0),
        "Residuals must be nonnegative",
    )?;
    check(
        target.is_finite()
            && target >= 0.0
            && stagnation_tolerance.is_finite()
            && stagnation_tolerance > 0.0,
        "Invalid residual diagnostic tolerance",
    )?;
    if history.last().is_some_and(|v| *v <= target) {
        return Ok(ResidualTrend::Converged);
    }
    if history.len() < 3 {
        return Ok(ResidualTrend::InsufficientData);
    }
    let n = history.len();
    let previous = history[n - 3].max(history[n - 2]);
    let latest = history[n - 1];
    if latest > history[0] * (1.0 + stagnation_tolerance) {
        Ok(ResidualTrend::Diverging)
    } else if previous - latest <= stagnation_tolerance * previous.max(1.0) {
        Ok(ResidualTrend::Stagnating)
    } else {
        Ok(ResidualTrend::Progressing)
    }
}

/// Dimensionless RMS residual using independent positive component scales.
pub fn normalized_residual_rms(residual: &[f64], scales: &[f64]) -> Result<f64> {
    check(
        !residual.is_empty() && residual.len() == scales.len(),
        "Residual and scale lengths must match and be nonzero",
    )?;
    finite_slice(residual, "Residual")?;
    finite_slice(scales, "Residual scales")?;
    numeric(
        scales.iter().all(|s| *s > 0.0),
        "Residual scales must be positive",
    )?;
    let normalized = residual
        .iter()
        .zip(scales)
        .map(|(r, s)| r / s)
        .collect::<Vec<_>>();
    stable_norm2(&normalized).map(|n| n / (residual.len() as f64).sqrt())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptanceStatus {
    ResidualAndStep,
    ResidualOnly,
    StepOnly,
    NotConverged,
}

/// Combine independent residual and relative-step tests without hiding which test passed.
pub fn assess_iteration_convergence(
    residual_norm: f64,
    residual_tolerance: f64,
    step_norm: f64,
    iterate_norm: f64,
    step_tolerance: f64,
) -> Result<AcceptanceStatus> {
    finite_slice(&[residual_norm, step_norm, iterate_norm], "Iteration norms")?;
    numeric(
        residual_norm >= 0.0 && step_norm >= 0.0 && iterate_norm >= 0.0,
        "Iteration norms must be nonnegative",
    )?;
    check(
        residual_tolerance.is_finite()
            && residual_tolerance >= 0.0
            && step_tolerance.is_finite()
            && step_tolerance >= 0.0,
        "Convergence tolerances must be finite and nonnegative",
    )?;
    let residual_ok = residual_norm <= residual_tolerance;
    let step_ok = step_norm <= step_tolerance * (1.0 + iterate_norm);
    Ok(match (residual_ok, step_ok) {
        (true, true) => AcceptanceStatus::ResidualAndStep,
        (true, false) => AcceptanceStatus::ResidualOnly,
        (false, true) => AcceptanceStatus::StepOnly,
        (false, false) => AcceptanceStatus::NotConverged,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct FixedPointReport {
    pub iterate: Vec<f64>,
    pub normalized_step: f64,
    pub iterations: usize,
    pub status: IterationStatus,
}

/// Finite-budget fixed-point iteration in a scaled Euclidean metric. Budget exhaustion
/// returns the latest finite iterate and is never labelled as convergence.
pub fn fixed_point_solve(
    initial: &[f64],
    scales: &[f64],
    tolerance: f64,
    max_iterations: usize,
    mut map: impl FnMut(&[f64]) -> Result<Vec<f64>>,
) -> Result<FixedPointReport> {
    check(
        !initial.is_empty() && initial.len() == scales.len(),
        "Fixed-point initial iterate and scales must match",
    )?;
    finite_slice(initial, "Initial iterate")?;
    finite_slice(scales, "Fixed-point scales")?;
    numeric(
        scales.iter().all(|s| *s > 0.0),
        "Fixed-point scales must be positive",
    )?;
    check(
        tolerance.is_finite() && tolerance > 0.0 && max_iterations > 0,
        "Fixed-point tolerance and budget must be positive",
    )?;
    let mut iterate = initial.to_vec();
    let mut normalized_step = f64::INFINITY;
    for iteration in 1..=max_iterations {
        let next = map(&iterate)?;
        check(
            next.len() == initial.len(),
            "Fixed-point map changed the iterate dimension",
        )?;
        finite_slice(&next, "Fixed-point map result")?;
        let delta = next
            .iter()
            .zip(&iterate)
            .map(|(a, b)| a - b)
            .collect::<Vec<_>>();
        normalized_step = normalized_residual_rms(&delta, scales)?;
        let converged = normalized_step <= tolerance;
        iterate = next;
        if converged {
            return Ok(FixedPointReport {
                iterate,
                normalized_step,
                iterations: iteration,
                status: IterationStatus::Converged,
            });
        }
    }
    Ok(FixedPointReport {
        iterate,
        normalized_step,
        iterations: max_iterations,
        status: IterationStatus::BudgetExhausted,
    })
}

/// Standard mixed absolute/relative tolerance with overflow-safe `hypot`-style scaling.
pub fn scaled_tolerance(absolute: f64, relative: f64, magnitude: f64) -> Result<f64> {
    check(
        absolute.is_finite()
            && relative.is_finite()
            && magnitude.is_finite()
            && absolute >= 0.0
            && relative >= 0.0
            && magnitude >= 0.0,
        "Tolerance arguments must be finite and nonnegative",
    )?;
    let relative_part = relative * magnitude;
    numeric(relative_part.is_finite(), "Relative tolerance overflowed")?;
    Ok(absolute.max(relative_part))
}
