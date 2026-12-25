//! A long thread or helix edge may carry more poles than one kernel curve holds. It is
//! interpolated again on fewer points, close enough to stay well inside the file accuracy.
use super::*;
use nurbs_core::practical_operations::interpolate_curve_with_end_tangents;

/// Points of the new curve; with its end tangents it stays inside the kernel limit.
const POINTS: usize = 250;
pub(super) const KERNEL_POLES: usize = 256;
/// Points between two of those at which the new curve is compared with the authored one.
const CHECKS: usize = 4;
const MAX_POLES: usize = 4096;
/// Largest distance to the authored curve (mm).
const REACH_MM: f64 = 5e-4;

/// The authored curve as pieces that the kernel can hold. Every piece keeps the poles and
/// knots of the original, so it is the same curve over its own domain.
struct Pieces(Vec<Curve>);

impl Pieces {
    fn new(c: &Curve) -> Result<Self> {
        let (p, n) = (c.degree, c.control_points.len());
        if n > MAX_POLES || c.weights.len() != n || c.knots.len() != n + p + 1 || !(1..=25).contains(&p) {
            return Err(refuse("A long spline edge has inconsistent or too many poles"));
        }
        let mut pieces = Vec::new();
        let mut first = p;
        while first < n {
            // Spans first..last use the poles first - p ..= last - 1.
            let mut last = (first + 200).min(n);
            while last < n && c.knots[last] == c.knots[last + 1] {
                last += 1;
            }
            let piece = Curve {
                degree: p,
                knots: c.knots[first - p..=last + p].to_vec(),
                control_points: c.control_points[first - p..last].to_vec(),
                weights: c.weights[first - p..last].to_vec(),
                periodic: false,
            };
            piece.validate()?;
            pieces.push(piece);
            first = last;
        }
        Ok(Self(pieces))
    }

    fn at(&self, t: f64) -> Result<Vec<f64>> {
        let piece = self.0.iter().find(|c| t <= c.domain()[1]).or(self.0.last());
        Ok(piece.ok_or_else(|| refuse("A long spline edge has no spans"))?.evaluate(t)?.point)
    }
}

/// Whether an edge geometry carries more poles than one kernel curve holds.
pub(super) fn is_long(entities: &BTreeMap<usize, Entity>, geometry: usize) -> Result<bool> {
    let parts = components(entities, geometry)?;
    let poles = match parts.as_slice() {
        [("B_SPLINE_CURVE_WITH_KNOTS", args)] => args.get(2),
        _ => component(&parts, "B_SPLINE_CURVE").and_then(|args| args.get(1)),
    };
    Ok(matches!(poles, Some(Value::List(poles)) if poles.len() > KERNEL_POLES))
}

pub(super) fn thinned(c: &Curve) -> Result<Curve> {
    let pieces = Pieces::new(c)?;
    let (a, b) = (c.knots[c.degree], c.knots[c.control_points.len()]);
    // The author put knots close together where the curve bends, so its spans are the steps.
    let mut parameters = c.knots[c.degree..=c.control_points.len()].to_vec();
    parameters.dedup();
    while parameters.len() > POINTS {
        let shortest = (1..parameters.len() - 1)
            .min_by(|&i, &j| {
                let span = |k: usize| parameters[k + 1] - parameters[k - 1];
                span(i).total_cmp(&span(j))
            })
            .unwrap_or(1);
        parameters.remove(shortest);
    }
    while parameters.len() < POINTS {
        let longest = (1..parameters.len())
            .max_by(|&i, &j| {
                (parameters[i] - parameters[i - 1]).total_cmp(&(parameters[j] - parameters[j - 1]))
            })
            .unwrap_or(1);
        parameters.insert(longest, parameters[longest - 1].midpoint(parameters[longest]));
    }
    let points = parameters.iter().map(|&t| pieces.at(t)).collect::<Result<Vec<_>>>()?;
    let first = (parameters[1] - a) * 0.01;
    let last = (b - parameters[POINTS - 2]) * 0.01;
    let slope = |t: f64, h: f64| -> Result<Vec<f64>> {
        let [p, q, r] = [pieces.at(t)?, pieces.at(t + h)?, pieces.at(t + 2. * h)?];
        Ok((0..p.len()).map(|k| (-3. * p[k] + 4. * q[k] - r[k]) / (2. * h)).collect())
    };
    let thin = interpolate_curve_with_end_tangents(&parameters, &points, &slope(a, first)?, &slope(b, -last)?)?;
    for (i, step) in (0..CHECKS).flat_map(|i| parameters.windows(2).map(move |step| (i, step))) {
        let t = step[0] + (step[1] - step[0]) * (i as f64 + 0.5) / CHECKS as f64;
        let gap = thin.evaluate(t)?.point.iter().zip(pieces.at(t)?).fold(0_f64, |sum, (x, y)| sum.hypot(x - y));
        if gap > REACH_MM {
            return Err(refuse("A long spline edge does not fit one kernel curve"));
        }
    }
    Ok(thin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_cubic_keeps_its_shape_on_fewer_poles() {
        let n = 340;
        let mut knots = vec![0.; 3];
        knots.extend((0..=n - 3).map(|i| i as f64));
        knots.extend([(n - 3) as f64; 3]);
        // Poles at the averages of their knots follow a helix evenly up to its ends.
        let turns = (0..n).map(|i| knots[i + 1..i + 4].iter().sum::<f64>() / 60.).collect::<Vec<_>>();
        let turn = |i: usize| turns[i];
        let c = Curve {
            degree: 3,
            knots,
            control_points: (0..n).map(|i| vec![5. * turn(i).cos(), 5. * turn(i).sin(), turn(i)]).collect(),
            weights: vec![1.; n],
            periodic: false,
        };
        let thin = thinned(&c).unwrap();
        assert!(thin.control_points.len() <= 256);
        assert_eq!(thin.domain(), [0., (n - 3) as f64]);
        let end = thin.evaluate((n - 3) as f64).unwrap().point;
        assert!(end.iter().zip(&c.control_points[n - 1]).all(|(x, y)| (x - y).abs() < 1e-9));
    }
}
