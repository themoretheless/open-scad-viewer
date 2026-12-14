//! Replace a nearly cylindrical or conical tensor patch by a one-span
//! linear ruling between its two end sections. The angular basis and both
//! native parameter intervals are retained, including a periodic angle.
//! The distance to the *new surface at the same UV* and the new carrier's
//! residual against an analytic primitive are different quantities.
use crate::{
    Error, Result,
    analysis::analytic_recognition::{AnalyticPrimitive, Recognition, recognize_analytic_surface},
    foundation::guards::{Budget, BudgetGuard},
    surface::Surface,
    surface_edit::transpose,
};
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};

pub const UNSUPPORTED: &str = "NURBS_ROTATIONAL_REDUCTION_UNSUPPORTED";

#[derive(Clone, Debug)]
pub struct RotationalReduction {
    pub surface: Surface,
    pub axial_u: bool,
    pub removed_poles: usize,
    pub deviation_upper_mm: f64,
    pub recognition: Recognition,
}

fn fail() -> Error {
    Error::new(
        UNSUPPORTED,
        "No clamped axial direction reduces to a verified cylinder or cone within tolerance",
    )
}

fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(fail)
}
fn upper_norm(squared: &Q) -> Result<f64> {
    if squared.is_zero() {
        return Ok(0.);
    }
    let mut x = squared.to_f64().ok_or_else(fail)?.sqrt();
    if x == 0. {
        x = f64::from_bits(1).sqrt();
    }
    for _ in 0..4 {
        if q(x)?.pow(2) >= *squared {
            return Ok(x);
        }
        x = x.next_up();
    }
    Err(fail())
}

fn ruled_target(s: &Surface) -> Option<Surface> {
    let m = s.control_points[0].len();
    let k = &s.knots_v;
    let (lo, hi) = (k[s.degree_v], k[m]);
    if s.periodic_v
        || s.degree_v == 0
        || lo >= hi
        || k[..=s.degree_v].iter().any(|&x| x != lo)
        || k[m..].iter().any(|&x| x != hi)
    {
        return None;
    }
    let mut target = s.clone();
    target.degree_v = 1;
    target.knots_v = vec![lo, lo, hi, hi];
    for row in &mut target.control_points {
        row.drain(1..m - 1);
    }
    for row in &mut target.weights {
        row.drain(1..m - 1);
    }
    Some(target)
}

// Linear precision reproduces the target's homogeneous lines on the source
// knot vector at its Greville abscissae, even for nonuniform repeated knots.
// For original coefficients (wP,w), elevated target (X*,w*), and target
// point T, the displacement is the rational convex combination of
// (wP-X*-(w-w*)T)/w. Maximize each affine component over the target box.
// All coefficients, including the knot averages, are exact binary64 lifts.
fn distance_bound(
    s: &Surface,
    target: &Surface,
    limit: &Q,
    guard: &mut BudgetGuard,
) -> Result<Option<Q>> {
    let m = s.control_points[0].len();
    let d = s.degree_v;
    let knots = &s.knots_v;
    let lo = q(knots[d])?;
    let span = (q(knots[m])? - &lo) * Q::from_integer(d.into());
    let mut clocks = Vec::with_capacity(m);
    for i in 0..m {
        guard.tick()?;
        let mut numerator = Q::zero();
        for &v in &knots[i + 1..=i + d] {
            numerator += q(v)? - &lo;
        }
        clocks.push(numerator / &span);
    }
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for p in target.control_points.iter().flatten() {
        for (k, b) in bounds.iter_mut().enumerate() {
            b[0] = b[0].min(p[k]);
            b[1] = b[1].max(p[k]);
        }
    }
    let mut largest = Q::zero();
    for (row, weights) in s.control_points.iter().zip(&s.weights) {
        let (w0, w1) = (q(weights[0])?, q(weights[m - 1])?);
        for i in 1..m - 1 {
            guard.tick()?;
            let t = &clocks[i];
            let (a, b) = ((Q::one() - t) * &w0, t * &w1);
            let w = q(weights[i])?;
            let dw = &w - &a - &b;
            let mut sq = Q::zero();
            for (k, range) in bounds.iter().enumerate() {
                let dx = &w * q(row[i][k])? - &a * q(row[0][k])? - &b * q(row[m - 1][k])?;
                let diff = if dw.is_zero() {
                    dx.abs()
                } else {
                    (&dx - &dw * q(range[0])?)
                        .abs()
                        .max((dx - &dw * q(range[1])?).abs())
                };
                sq += diff.pow(2);
            }
            sq /= w.pow(2);
            if sq > *limit {
                return Ok(None);
            }
            largest = largest.max(sq);
        }
    }
    Ok(Some(largest))
}

/// Return the simplest admitted rotational support. No topology or edges
/// are changed here. A B-rep client must verify every retained trim.
pub fn reduce_revolved_surface(
    s: &Surface,
    tolerance_mm: f64,
    analytic_tolerance_mm: f64,
    budget: &Budget,
) -> Result<RotationalReduction> {
    s.validate()?;
    if !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
        || !analytic_tolerance_mm.is_finite()
        || analytic_tolerance_mm <= 0.
        || s.control_points.iter().flatten().any(|p| p.len() != 3)
        || s.weights.iter().flatten().any(|w| *w <= 0.)
        || s.degree_u.max(s.degree_v) > 16
        || s.control_points
            .len()
            .saturating_mul(s.control_points[0].len())
            > 65536
    {
        return Err(fail());
    }
    let mut guard = budget.guard("rotational-reduction");
    let limit = q(tolerance_mm)?.pow(2);
    let mut result = None::<RotationalReduction>;
    for axial_u in [false, true] {
        guard.check()?;
        let transposed;
        let source = if axial_u {
            transposed = transpose(s)?;
            &transposed
        } else {
            s
        };
        // A nondegenerate angular section requires degree at least two.
        if source.degree_u < 2 {
            continue;
        }
        let Some(target) = ruled_target(source) else {
            continue;
        };
        let removed_poles = source.control_points.len() * (source.control_points[0].len() - 2);
        if result
            .as_ref()
            .is_some_and(|best| best.removed_poles >= removed_poles)
        {
            continue;
        }
        let Some(sq) = distance_bound(source, &target, &limit, &mut guard)? else {
            continue;
        };
        let deviation_upper_mm = upper_norm(&sq)?;
        if deviation_upper_mm > tolerance_mm {
            continue;
        }
        let Some(recognition) =
            recognize_analytic_surface(&target, analytic_tolerance_mm.min(tolerance_mm))?
        else {
            continue;
        };
        if !matches!(
            recognition.primitive,
            AnalyticPrimitive::Cylinder { .. } | AnalyticPrimitive::Cone { .. }
        ) {
            continue;
        }
        let surface = if axial_u { transpose(&target)? } else { target };
        result = Some(RotationalReduction {
            surface,
            axial_u,
            removed_poles,
            deviation_upper_mm,
            recognition,
        });
    }
    guard.check()?;
    result.ok_or_else(fail)
}
