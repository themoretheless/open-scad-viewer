//! Splines through points that are solved for one by one.
use super::*;

/// Pieces of one fitted curve: each takes four controls at least, and a curve
/// holds 256.
const PIECES: usize = 63;

fn refused(message: impl Into<String>) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

pub(super) fn breaks(curve: &Curve) -> Vec<f64> {
    let [a, b] = curve.domain();
    let mut all: Vec<f64> = curve
        .knots
        .iter()
        .copied()
        .filter(|k| (a..=b).contains(k))
        .collect();
    all.dedup();
    all
}

/// A value and its speed.
pub(crate) type Jet = (Vec<f64>, Vec<f64>);

/// A quintic spline with continuous tangent through the values and speeds of a
/// function, divided until it is within `tolerance` between them.
pub(crate) fn fit(
    breaks: &[f64],
    tolerance: f64,
    guard: &mut BudgetGuard,
    value: &mut dyn FnMut(f64) -> Result<Jet>,
    error_at: &mut Deviation<'_>,
) -> Result<Curve> {
    fit_beside(breaks, tolerance, guard, &mut |s, _| value(s), error_at)
}

/// The same for a function whose speed may jump at the breaks: it is also told a place on
/// the side it is asked for.
pub(crate) fn fit_beside(
    breaks: &[f64],
    tolerance: f64,
    guard: &mut BudgetGuard,
    value: &mut dyn FnMut(f64, f64) -> Result<Jet>,
    error_at: &mut Deviation<'_>,
) -> Result<Curve> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut open: Vec<[f64; 2]> = breaks.windows(2).rev().map(|w| [w[0], w[1]]).collect();
    while let Some([a, b]) = open.pop() {
        guard.tick()?;
        let (left, right) = (value(a, b)?, value(b, a)?);
        let [low, high] = [0.3, 0.7].map(|s| a + (b - a) * s);
        let inner = [value(low, b)?.0, value(high, a)?.0];
        let net = quintic(&left, &right, b - a, &inner);
        let mut worst = 0f64;
        for s in [0.12, 0.5, 0.88, 0.3, 0.7] {
            let t = a + (b - a) * s;
            worst = worst.max(error_at(t, &bernstein(&net, s), &value(t, b)?.0)?);
        }
        if worst <= tolerance {
            pieces.push(([a, b], net));
            continue;
        }
        let middle = a.midpoint(b);
        if pieces.len() + open.len() >= PIECES || !(a < middle && middle < b) {
            return Err(refused(format!(
                "The new boundary needs more than {PIECES} pieces to stay within {tolerance} mm"
            )));
        }
        open.push([middle, b]);
        open.push([a, middle]);
    }
    let count = pieces.len();
    let curve = simplest(join(pieces));
    if curve.control_points.len() > 256 {
        return Err(refused(format!(
            "The new boundary needs more than {count} pieces to stay within {tolerance} mm"
        )));
    }
    Ok(curve)
}

fn bernstein(net: &[Vec<f64>; 6], s: f64) -> Vec<f64> {
    let r = 1. - s;
    let basis = [
        r.powi(5),
        5. * s * r.powi(4),
        10. * s * s * r.powi(3),
        10. * s.powi(3) * r * r,
        5. * s.powi(4) * r,
        s.powi(5),
    ];
    (0..net[0].len())
        .map(|k| net.iter().zip(basis).map(|(p, b)| p[k] * b).sum())
        .collect()
}

fn quintic(left: &Jet, right: &Jet, h: f64, inner: &[Vec<f64>; 2]) -> [Vec<f64>; 6] {
    let toward = |(p, d): &Jet, h: f64| -> Vec<f64> {
        p.iter().zip(d).map(|(p, d)| p + d * h / 5.).collect()
    };
    let zero = vec![0.; left.0.len()];
    let mut net = [
        left.0.clone(),
        toward(left, h),
        zero.clone(),
        zero,
        toward(right, -h),
        right.0.clone(),
    ];
    let [low, high] = [bernstein(&net, 0.3), bernstein(&net, 0.7)];
    let (x, y) = (
        10. * 0.3 * 0.3 * 0.7f64.powi(3),
        10. * 0.3f64.powi(3) * 0.7 * 0.7,
    );
    for k in 0..net[0].len() {
        let (a, b) = (inner[0][k] - low[k], inner[1][k] - high[k]);
        net[2][k] = (a * x - b * y) / (x * x - y * y);
        net[3][k] = (b * x - a * y) / (x * x - y * y);
    }
    net
}

/// Pieces with equal speeds at a joint need no control point there.
fn join(pieces: Vec<([f64; 2], [Vec<f64>; 6])>) -> Curve {
    let (first, last) = (pieces[0].0[0], pieces[pieces.len() - 1].0[1]);
    let mut curve = Curve {
        degree: 5,
        knots: vec![first; 6],
        control_points: vec![],
        weights: vec![],
        periodic: false,
    };
    for (i, ([a, b], net)) in pieces.iter().enumerate() {
        let mut from = 0;
        if i > 0 {
            let [before, _] = pieces[i - 1].0;
            let ([.., p, joint], q) = (&pieces[i - 1].1, &net[1]);
            let share = (a - before) / (b - before);
            let smooth = p.iter().zip(q).zip(joint).all(|((p, q), x)| {
                (p + (q - p) * share - x).abs() <= 1e-12 * (p.abs() + q.abs()).max(1e-6)
            });
            if smooth {
                curve.control_points.pop();
            }
            curve
                .knots
                .extend(std::iter::repeat_n(*a, if smooth { 4 } else { 5 }));
            from = 1;
        }
        curve.control_points.extend(net[from..].iter().cloned());
    }
    curve.knots.extend([last; 6]);
    curve.weights = vec![1.; curve.control_points.len()];
    curve
}

/// A straight line travelled evenly is a line, not a quintic.
fn simplest(curve: Curve) -> Curve {
    let [a, b] = curve.domain();
    let (Some(p), Some(q)) = (curve.control_points.first(), curve.control_points.last()) else {
        return curve;
    };
    let size = p.iter().zip(q).fold(0f64, |n, (x, y)| n.max((x - y).abs()));
    let even = curve.control_points.iter().enumerate().all(|(i, c)| {
        let share = (curve.knots[i + 1..=i + 5].iter().sum::<f64>() / 5. - a) / (b - a);
        c.iter()
            .zip(p.iter().zip(q))
            .all(|(c, (p, q))| (p + (q - p) * share - c).abs() <= 1e-10 * size)
    });
    if !even {
        return curve;
    }
    let ends = vec![p.clone(), q.clone()];
    Curve {
        degree: 1,
        knots: vec![a, a, b, b],
        control_points: ends,
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// An interval with the net of its quintic.
type Piece = ([f64; 2], [Vec<f64>; 6]);

/// The distance at a parameter between a fitted value and the true one.
pub(crate) type Deviation<'a> = dyn FnMut(f64, &[f64], &[f64]) -> Result<f64> + 'a;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_over_many_spans_is_a_line() {
        let breaks: Vec<f64> = (0..=150).map(f64::from).collect();
        let budget = nurbs_core::foundation::guards::Budget::new(1_000_000, 8, 60_000).unwrap();
        let mut value = |t: f64| Ok((vec![2. * t, 1.], vec![2., 0.]));
        let mut off = |_: f64, a: &[f64], b: &[f64]| Ok((a[0] - b[0]).hypot(a[1] - b[1]));
        let line = fit(
            &breaks,
            1e-9,
            &mut budget.guard("fit"),
            &mut value,
            &mut off,
        )
        .unwrap();
        assert_eq!((line.degree, line.control_points.len()), (1, 2));
    }
}
