//! Whole-chart certificate for a polynomial Bezier patch with a U pole.
use super::*;

pub(super) fn positive(
    net: &Poly,
    depth: usize,
    allow_low_side: bool,
    work: &mut usize,
    limit: usize,
) -> Result<bool> {
    if *work >= limit {
        return Ok(false);
    }
    *work += 1;
    if net.iter().flatten().all(|c| c.lo >= 0.)
        && (allow_low_side || net.iter().any(|row| row[0].lo > 0.))
        && net.iter().any(|row| row.last().unwrap().lo > 0.)
    {
        return Ok(true);
    }
    if depth == 0 || net.iter().flatten().all(|c| c.hi <= 0.) {
        return Ok(false);
    }
    for u in [[0., 0.5], [0.5, 1.]] {
        for v in [[0., 0.5], [0.5, 1.]] {
            if !positive(
                &restrict(net, [u, v])?,
                depth - 1,
                allow_low_side && v[0] == 0.,
                work,
                limit,
            )? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn propose(samples: &[[f64; 3]]) -> [f64; 3] {
    let mut frame =
        std::array::from_fn(|k| samples.iter().map(|v| v[k]).sum::<f64>() / samples.len() as f64);
    for _ in 0..1000 {
        let worst = samples
            .iter()
            .min_by(|a, b| dot(frame, **a).total_cmp(&dot(frame, **b)))
            .unwrap();
        if dot(frame, *worst) > 0.03 {
            break;
        }
        for k in 0..3 {
            frame[k] += worst[k];
        }
    }
    frame
}

pub(super) fn certify(s: &Surface, end: usize, limit: usize) -> Result<Report> {
    let mut r = Report {
        proven: false,
        cells: 0,
        reason: "direction-cones-unproven",
        weighted_bounds: None,
        dominance_margin_lower: None,
        band_margins_lower: None,
        source_frame: None,
    };
    let (p, q) = (s.degree_u, s.degree_v);
    let clamped = |k: &[f64], d: usize| {
        k.len() == 2 * (d + 1)
            && k[..=d].iter().all(|&x| x == k[0])
            && k[d + 1..].iter().all(|&x| x == k[d + 1])
    };
    if !(1..=16).contains(&p)
        || !(1..=16).contains(&q)
        || s.periodic_u
        || s.periodic_v
        || !clamped(&s.knots_u, p)
        || !clamped(&s.knots_v, q)
        || s.control_points[0][0].len() != 3
        || !s
            .weights
            .iter()
            .flatten()
            .all(|&w| w == s.weights[0][0] && w > 0.)
    {
        return Ok(r);
    }
    let index = |i| if end == 0 { i } else { p - i };
    let pole = &s.control_points[index(0)][0];
    if !s.control_points[index(0)].iter().all(|v| v == pole) {
        return Ok(r);
    }
    let mut radial = Vec::new();
    let mut angular = Vec::new();
    for i in 0..9 {
        for j in 0..9 {
            let parameter = |k: &[f64], d: usize, i: usize| {
                k[d] + (k[d + 1] - k[d]) * (0.01 + 0.98 * i as f64 / 8.)
            };
            let jets =
                s.derivatives(parameter(&s.knots_u, p, i), parameter(&s.knots_v, q, j), 1)?;
            for (v, sign, rows) in [
                (jets[1][0], if end == 0 { 1. } else { -1. }, &mut radial),
                (jets[0][1], 1., &mut angular),
            ] {
                let norm = dot(v, v).sqrt();
                if norm == 0. || !norm.is_finite() {
                    return Ok(r);
                }
                rows.push(v.map(|x| sign * x / norm));
            }
        }
    }
    // Radial displacement has the same sign in both projections; angular
    // displacement has opposite signs. Their sum along an L cannot vanish.
    for sign in [1., -1.] {
        let mut samples = radial.clone();
        samples.extend(angular.iter().map(|v| v.map(|x| x * sign)));
        let frame = propose(&samples);
        for axis in 0..2 {
            let mut net = vec![
                vec![I::point(0.); if axis == 0 { q + 1 } else { p + 1 }];
                if axis == 0 { p } else { q }
            ];
            for (i, row) in net.iter_mut().enumerate() {
                for (j, c) in row.iter_mut().enumerate() {
                    let (u, v) = if axis == 0 { (i, j) } else { (j, i) };
                    let a = &s.control_points[index(u)][v];
                    let b = &s.control_points[index(u + usize::from(axis == 0))]
                        [v + usize::from(axis == 1)];
                    for k in 0..3 {
                        if a[k] != b[k] {
                            *c = add(
                                *c,
                                mul(
                                    I::point(b[k]).sub(I::point(a[k]))?,
                                    I::point(frame[k] * if axis == 0 { 1. } else { sign }),
                                )?,
                            )?;
                        }
                    }
                }
            }
            if !positive(&net, 4, axis == 1, &mut r.cells, limit)? {
                return Ok(r);
            }
        }
    }
    r.proven = true;
    r.reason = "global-polynomial-pole-direction-cones";
    Ok(r)
}
