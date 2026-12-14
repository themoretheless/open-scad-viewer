//! Independent sparse validation of a single knot insertion on stored poles.
//! The Cox-de Boor basis relation has at most two nonzero coefficients per
//! new pole. Clear the knot denominator rather than recomputing the proposal's
//! interpolation factors. The weight channel and all three weighted XYZ
//! channels must satisfy the same relation at the same tensor-wide gauge.
use super::{Curve, PResult, Q, Work};

fn scaled(c: &Curve, i: usize, factor: &Q, w: &mut Work) -> PResult<Vec<Q>> {
    let weight = w.lift(c.weights[i])?;
    let weight = w.op(&weight, factor, |x, y| x * y)?;
    let mut p = Vec::with_capacity(4);
    for &x in &c.control_points[i] {
        let q = w.lift(x)?;
        p.push(w.op(&q, &weight, |x, y| x * y)?);
    }
    p.push(weight);
    Ok(p)
}

pub(super) fn verify(
    source: &Curve,
    stored: &Curve,
    knot: f64,
    original_gauge: f64,
    stored_gauge: f64,
    w: &mut Work,
) -> PResult<bool> {
    let k = &source.knots;
    let degree = source.degree;
    let split = k.partition_point(|&x| x <= knot);
    let fixed = k.partition_point(|&x| x < knot);
    let n = source.weights.len();
    if source.periodic
        || stored.periodic
        || stored.degree != degree
        || stored.knots.len() != k.len() + 1
        || stored.weights.len() != n + 1
        || split <= degree
        || split > n
        || fixed + degree < split
        || k[..split] != stored.knots[..split]
        || stored.knots[split] != knot
        || k[split..] != stored.knots[split + 1..]
    {
        return Ok(false);
    }
    let a = w.lift(original_gauge)?;
    let b = w.lift(stored_gauge)?;
    let t = w.lift(knot)?;
    for i in 0..=n {
        // Unaffected left and right basis functions. The scale is fixed by
        // the first weight of the *surface*, never by the current row.
        if i < split - degree || i >= fixed {
            let old = if i < split - degree { i } else { i - 1 };
            if stored.control_points[i] != source.control_points[old] {
                return Ok(false);
            }
            let x = w.lift(stored.weights[i])?;
            let y = w.lift(source.weights[old])?;
            if w.op(&x, &a, |x, a| x * a)? != w.op(&y, &b, |y, b| y * b)? {
                return Ok(false);
            }
            continue;
        }
        if !(k[i] < knot && knot < k[i + degree]) {
            return Ok(false);
        }
        let lo = w.lift(k[i])?;
        let hi = w.lift(k[i + degree])?;
        let span = w.op(&hi, &lo, |x, y| x - y)?;
        let left = w.op(&hi, &t, |x, y| x - y)?;
        let right = w.op(&t, &lo, |x, y| x - y)?;
        let target = scaled(stored, i, &w.op(&span, &a, |x, y| x * y)?, w)?;
        let u = scaled(source, i - 1, &w.op(&left, &b, |x, y| x * y)?, w)?;
        let v = scaled(source, i, &w.op(&right, &b, |x, y| x * y)?, w)?;
        for (j, c) in target.iter().enumerate() {
            if c != &w.op(&u[j], &v[j], |x, y| x + y)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn altered_cartesian_and_denominator_channels_and_knot_vectors_fail() {
        let c = Curve {
            degree: 2,
            periodic: false,
            knots: vec![0., 0., 0., 1., 1., 1.],
            weights: vec![1., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![0., 1., 0.], vec![1., 2., 0.]],
        };
        let mut stored = Curve {
            degree: 2,
            periodic: false,
            knots: vec![0., 0., 0., 0.25, 1., 1., 1.],
            weights: vec![4.; 4],
            control_points: vec![
                vec![0., 0., 0.],
                vec![0., 0.25, 0.],
                vec![0.25, 1.25, 0.],
                vec![1., 2., 0.],
            ],
        };
        let verify_row = |s: &Curve| {
            verify(
                &c,
                s,
                0.25,
                1.,
                4.,
                &mut Work {
                    used: 0,
                    limit: 10000,
                },
            )
            .unwrap()
        };
        assert!(verify_row(&stored));
        for i in 0..4 {
            let mut bad = stored.clone();
            bad.control_points[i][2] = f64::from_bits(1);
            assert!(!verify_row(&bad));
            bad = stored.clone();
            bad.weights[i] = 4_f64.next_down();
            assert!(!verify_row(&bad));
        }
        stored.knots[3] = 0.25_f64.next_up();
        assert!(!verify_row(&stored));
    }
}
