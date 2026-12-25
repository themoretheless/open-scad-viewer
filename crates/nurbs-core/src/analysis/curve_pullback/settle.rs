//! Moves a curve onto the common trace of the two surfaces that it separates.
use super::*;

const ROUNDS: usize = 16;
const SAMPLES: usize = 96;
/// Share of the tolerance that two surfaces may still disagree by after the last round.
const SETTLED: f64 = 0.02;

/// Each sample goes to the middle of its two projections until they meet. Tangent surfaces
/// never quite meet; the middle between them is then the best common curve. This is only a
/// proposal: the caller proves it on both surfaces.
pub fn settle_between(c: &Curve, surfaces: [&Surface; 2], limits: Limits) -> Result<Curve> {
    c.validate()?;
    let [a, b] = c.domain();
    let mut parameters = (0..SAMPLES).map(|i| a + (b - a) * i as f64 / SAMPLES as f64).collect::<Vec<_>>();
    parameters.push(b);
    let gap = |p: &[f64], q: &[f64]| p.iter().zip(q).fold(0_f64, |sum, (x, y)| sum.hypot(x - y));
    let mut evaluations = 0;
    let mut current = c.clone();
    for _ in 0..ROUNDS {
        let mut lifted = Vec::with_capacity(2);
        for s in surfaces {
            let uv = sample_parameters(&current, s, &parameters, limits, &mut evaluations)?;
            lifted.push(uv.iter().map(|p| Ok(s.evaluate_across_seam(p[0], p[1])?.point)).collect::<Result<Vec<_>>>()?);
        }
        let apart = lifted[0].iter().zip(&lifted[1]).map(|(p, q)| gap(p, q)).fold(0., f64::max);
        let mut points = lifted[0]
            .iter()
            .zip(&lifted[1])
            .map(|(p, q)| p.iter().zip(q).map(|(x, y)| x + (y - x) / 2.).collect::<Vec<f64>>())
            .collect::<Vec<_>>();
        let ends = [c.evaluate(a)?.point, c.evaluate(b)?.point];
        if gap(&ends[0], &ends[1]) == 0. {
            points[SAMPLES] = points[0].clone();
        }
        let h = parameters[1] - a;
        // Fourth-order one-sided differences: the end slopes must not be worse than the fit.
        let slope = |at: [usize; 5], sign: f64| -> Vec<f64> {
            (0..3)
                .map(|k| {
                    let sum: f64 = at.iter().zip([-25., 48., -36., 16., -3.]).map(|(&i, w)| w * points[i][k]).sum();
                    sign * sum / (12. * h)
                })
                .collect()
        };
        let n = SAMPLES;
        current = interpolate_curve_with_end_tangents(
            &parameters,
            &points,
            &slope([0, 1, 2, 3, 4], 1.),
            &slope([n, n - 1, n - 2, n - 3, n - 4], -1.),
        )?;
        if apart <= SETTLED * limits.tolerance {
            break;
        }
    }
    Ok(current)
}

/// The point nearest to all `surfaces` at once, or `None` when `point` is within the
/// tolerance of each of them already.
pub fn settle_point(point: [f64; 3], surfaces: &[Surface], limits: Limits) -> Result<Option<[f64; 3]>> {
    const POINT_ROUNDS: usize = 200;
    let mut evaluations = 0;
    let mut current = point;
    for round in 0..POINT_ROUNDS {
        let mut sum = [0.; 3];
        let mut worst = 0_f64;
        // Only the first parameter is sampled; a curve needs a second, distinct end.
        let ray = Curve::from_polyline(vec![current.to_vec(), vec![current[0] + 1., current[1], current[2]]])?;
        for s in surfaces {
            let uv = sample_parameters(&ray, s, &[ray.domain()[0]], limits, &mut evaluations)?;
            let p = s.evaluate_across_seam(uv[0][0], uv[0][1])?.point;
            worst = worst.max(dot(sub(&p, &current), sub(&p, &current)).sqrt());
            (0..3).for_each(|k| sum[k] += p[k]);
        }
        if round == 0 && worst <= limits.tolerance {
            return Ok(None);
        }
        if worst <= SETTLED * limits.tolerance {
            break;
        }
        current = sum.map(|x| x / surfaces.len() as f64);
    }
    Ok(Some(current))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(o: [f64; 3], a: [f64; 3], b: [f64; 3]) -> Surface {
        let at = |u: f64, v: f64| (0..3).map(|k| o[k] + u * a[k] + v * b[k]).collect::<Vec<_>>();
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![vec![at(0., 0.), at(0., 1.)], vec![at(1., 0.), at(1., 1.)]],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        }
    }

    #[test]
    fn a_curve_beside_both_planes_moves_to_their_corner() {
        let floor = plane([-5., -5., 0.], [10., 0., 0.], [0., 10., 0.]);
        let wall = plane([-5., 0., -5.], [10., 0., 0.], [0., 0., 10.]);
        let limits = Limits { tolerance: 0.01, max_segments: 256, max_iterations: 32, agreement_cells: 100_000 };
        let beside = |d: f64| Curve::from_polyline(vec![vec![-2., d, -d], vec![2., d, -d]]).unwrap();
        let moved = settle_between(&beside(0.03), [&floor, &wall], limits).unwrap();
        for t in [0., 0.3, 1.] {
            let [a, b] = moved.domain();
            let p = moved.evaluate(a + (b - a) * t).unwrap().point;
            assert!(p[1].abs() < 1e-3 && p[2].abs() < 1e-3, "{p:?}");
        }
        let side = plane([1., -5., -5.], [0., 10., 0.], [0., 0., 10.]);
        let corner = settle_point([1.03, 0.02, -0.02], &[floor, wall, side], limits).unwrap().unwrap();
        assert!((corner[0] - 1.).abs() < 1e-3 && corner[1].abs() < 1e-3 && corner[2].abs() < 1e-3, "{corner:?}");
    }
}
