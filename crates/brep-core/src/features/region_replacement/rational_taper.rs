//! Degree elevation and multiplication by an affine setback in the source clock.
use super::refused;
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::{Result, curve::Curve};

/// Evaluate the local homogeneous spline blossom on a nonempty source span.
fn blossom(poles: &[[Q; 4]], knots: &[Q], span: usize, args: &[&Q]) -> Result<[Q; 4]> {
    let p = args.len();
    let mut rows = poles[span - p..=span].to_vec();
    for (r, &t) in args.iter().enumerate() {
        for j in (r + 1..=p).rev() {
            let i = span - p + j;
            let alpha = (t - &knots[i]) / (&knots[i + p - r] - &knots[i]);
            rows[j] =
                std::array::from_fn(|k| &rows[j - 1][k] + &alpha * (&rows[j][k] - &rows[j - 1][k]));
        }
    }
    rows.pop()
        .ok_or_else(|| refused("Empty taper blossom span"))
}

pub(super) fn multispan(edge: &Curve, widths: [f64; 2]) -> Result<(Curve, Vec<f64>)> {
    let p = edge.degree;
    let n = edge.control_points.len();
    let [a, b] = edge.domain();
    if edge.periodic
        || !(1..8).contains(&p)
        || edge.knots[..=p].iter().any(|x| *x != a)
        || edge.knots[n..].iter().any(|x| *x != b)
    {
        return Err(refused(
            "Expected a clamped rational taper of degree at most seven",
        ));
    }
    let mut curve = edge.clone();
    curve.degree += 1;
    curve.knots.clear();
    for (i, &k) in edge.knots.iter().enumerate() {
        if i == 0 || k != edge.knots[i - 1] {
            curve.knots.push(k);
        }
        curve.knots.push(k);
    }
    let count = curve.knots.len() - curve.degree - 1;
    if count > 256 {
        return Err(refused("Elevated taper exceeds the control point budget"));
    }
    let exact = |v: f64| Q::from_float(v).ok_or_else(|| refused("Unrepresentable taper spline"));
    let knots: Vec<_> = edge
        .knots
        .iter()
        .copied()
        .map(exact)
        .collect::<Result<_>>()?;
    let elevated: Vec<_> = curve
        .knots
        .iter()
        .copied()
        .map(exact)
        .collect::<Result<_>>()?;
    let poles: Vec<_> = edge
        .control_points
        .iter()
        .zip(&edge.weights)
        .map(|(xyz, w)| {
            let weight = exact(*w)?;
            let [x, y, z] = [exact(xyz[0])?, exact(xyz[1])?, exact(xyz[2])?];
            Ok([x * &weight, y * &weight, z * &weight, weight])
        })
        .collect::<Result<_>>()?;
    let (w0, w1, ea, eb) = (exact(widths[0])?, exact(widths[1])?, exact(a)?, exact(b)?);
    let width_at = |x: &Q| &w0 + (x - &ea) * (&w1 - &w0) / (&eb - &ea);
    let rounded = |x: Q| {
        x.to_f64()
            .filter(|f| f.is_finite())
            .ok_or_else(|| refused("Unrepresentable rational taper control"))
    };
    curve.control_points.clear();
    curve.weights.clear();
    let mut scalar = Vec::with_capacity(count);
    for i in 0..count {
        let span = (p..n)
            .find(|&k| {
                edge.knots[k] < edge.knots[k + 1]
                    && edge.knots[k] >= curve.knots[i]
                    && edge.knots[k + 1] <= curve.knots[i + p + 2]
            })
            .ok_or_else(|| refused("Missing taper basis support span"))?;
        let args = &elevated[i + 1..=i + p + 1];
        let mut sum: [Q; 4] = std::array::from_fn(|_| Q::zero());
        let mut numerator = Q::zero();
        // Symmetrize the product blossom: each argument in turn supplies
        // the linear factor; the other p evaluate the original spline.
        for (skip, x) in args.iter().enumerate() {
            let rest: Vec<_> = args
                .iter()
                .enumerate()
                .filter_map(|(j, q)| (j != skip).then_some(q))
                .collect();
            let value = blossom(&poles, &knots, span, &rest)?;
            numerator += width_at(x) * &value[3];
            for (acc, v) in sum.iter_mut().zip(value) {
                *acc += v;
            }
        }
        if sum[3] <= Q::zero() {
            return Err(refused("Nonpositive elevated taper weight"));
        }
        curve.control_points.push(
            sum[..3]
                .iter()
                .map(|v| rounded(v / &sum[3]))
                .collect::<Result<_>>()?,
        );
        scalar.push(rounded(numerator / &sum[3])?);
        curve
            .weights
            .push(rounded(&sum[3] / Q::from_integer((p + 1).into()))?);
    }
    curve.validate()?;
    Ok((curve, scalar))
}
