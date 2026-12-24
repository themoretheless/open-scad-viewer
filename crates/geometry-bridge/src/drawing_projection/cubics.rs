//! Edges that SVG has no command for, as cubic spans. The distance is bounded for the whole span, not sampled:
//! the difference of both curves, times the weight function, is a polynomial inside the hull of its coefficients.
use super::{Result, input};
use nurbs_core::{curve::Curve, curve_extrema::bernstein_product};

const MAX_DEPTH: u32 = 12;

/// Cubic with the ends and the end tangents of a Bézier span.
fn hermite(span: &Curve) -> [[f64; 3]; 4] {
    let (p, w, n) = (&span.control_points, &span.weights, span.degree);
    let step = |from: usize, to: usize| -> [f64; 3] {
        std::array::from_fn(|k| p[from][k] + (p[to][k] - p[from][k]) * n as f64 * w[to] / (3. * w[from]))
    };
    let end = |i: usize| std::array::from_fn(|k| p[i][k]);
    [end(0), step(0, 1), step(n, n - 1), end(n)]
}

/// Upper bound of the distance between points of both curves with the same parameter.
fn distance(span: &Curve, cubic: &[[f64; 3]; 4]) -> f64 {
    let gaps: [Vec<f64>; 3] = std::array::from_fn(|k| {
        let curve: Vec<f64> = span.control_points.iter().zip(&span.weights).map(|(p, w)| p[k] * w).collect();
        let raised = bernstein_product(&curve, &[1.; 4]);
        let other = bernstein_product(&span.weights, &cubic.map(|p| p[k]));
        raised.iter().zip(&other).map(|(a, b)| a - b).collect()
    });
    let lightest = span.weights.iter().copied().fold(f64::INFINITY, f64::min);
    (0..gaps[0].len()).map(|i| gaps[0][i].hypot(gaps[1][i]).hypot(gaps[2][i])).fold(0., f64::max) / lightest
}

/// Cubics along a Bézier span with positive weights, nowhere farther from it than `tolerance`.
pub(super) fn fit(span: &Curve, tolerance: f64, out: &mut Vec<Curve>) -> Result<()> {
    let mut open = vec![(span.clone(), 0)];
    while let Some((span, depth)) = open.pop() {
        let cubic = hermite(&span);
        if distance(&span, &cubic) <= tolerance {
            out.push(Curve {
                degree: 3,
                knots: [[0.; 4], [1.; 4]].concat(),
                control_points: cubic.map(|p| p.to_vec()).to_vec(),
                weights: vec![1.; 4],
                periodic: false,
            });
        } else if depth == MAX_DEPTH {
            return Err(input("Drawing curve projection tolerance is unresolved"));
        } else {
            let [a, b] = span.domain();
            let halves = span.split((a + b) * 0.5)?;
            open.extend(halves.into_iter().rev().map(|half| (half, depth + 1)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(span: &Curve, tolerance: f64) -> usize {
        let mut cubics = vec![];
        fit(span, tolerance, &mut cubics).unwrap();
        // Halves of the parameter range: every cubic is found again by its ends.
        let [a, b] = span.domain();
        let near = |p: &[f64]| {
            (0..=20_000)
                .map(|i| span.evaluate(a + (b - a) * f64::from(i) / 20_000.).unwrap().point)
                .map(|q| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt())
                .fold(f64::INFINITY, f64::min)
        };
        for cubic in &cubics {
            for t in [0., 0.21, 0.5, 0.83, 1.] {
                assert!(near(&cubic.evaluate(t).unwrap().point) <= tolerance + 1e-3);
            }
        }
        for pair in cubics.windows(2) {
            assert_eq!(pair[0].control_points[3], pair[1].control_points[0]);
        }
        cubics.len()
    }

    fn quintic(weights: [f64; 6]) -> Curve {
        Curve {
            degree: 5,
            knots: [[0.; 6], [1.; 6]].concat(),
            control_points: vec![
                vec![0., 0., 0.],
                vec![1., 3., 0.],
                vec![3., 4., 1.],
                vec![5., 2., 1.],
                vec![6., 1., 0.],
                vec![9., 2., 0.],
            ],
            weights: weights.to_vec(),
            periodic: false,
        }
    }

    #[test]
    fn a_quintic_needs_few_cubics_and_more_of_them_for_a_finer_tolerance() {
        let coarse = check(&quintic([1.; 6]), 1e-3);
        let fine = check(&quintic([1.; 6]), 1e-6);
        assert!((2..=16).contains(&coarse), "{coarse}");
        assert!(coarse < fine && fine <= 128, "{fine}");
    }

    #[test]
    fn weights_are_part_of_the_bound() {
        assert!(check(&quintic([1., 2., 0.5, 3., 1., 1.5]), 1e-3) <= 32);
    }

    #[test]
    fn a_cubic_in_disguise_stays_one_span() {
        let mut span = quintic([1.; 6]);
        span.control_points = (0..6).map(|i| vec![f64::from(i), f64::from(i) * 2., 0.]).collect();
        assert_eq!(check(&span, 1e-9), 1);
    }
}
