//! Rejection-only point witness for small, single-span rational Bezier charts.
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
use nurbs_core::surface::Surface;
use std::array::from_fn;

pub(super) const MAX_DEGREE: usize = 16;

fn basis(degree: usize, t: &Q) -> Vec<Q> {
    let mut row = vec![Q::one()];
    let complement = Q::one() - t;
    for _ in 0..degree {
        let mut next = vec![Q::zero(); row.len() + 1];
        for (i, b) in row.iter().enumerate() {
            next[i] += b * &complement;
            next[i + 1] += b * t;
        }
        row = next;
    }
    row
}

fn basis_jets(degree: usize, knots: &[f64], value: f64) -> Option<[Vec<Q>; 3]> {
    let a = *knots.first()?;
    let b = *knots.last()?;
    if !(2..=MAX_DEGREE).contains(&degree)
        || knots.len() != 2 * (degree + 1)
        || !(a < value && value < b)
        || !knots[..=degree].iter().all(|x| *x == a)
        || !knots[degree + 1..].iter().all(|x| *x == b)
    {
        return None;
    }
    let a = Q::from_float(a)?;
    let t = (Q::from_float(value)? - &a) / (Q::from_float(b)? - &a);
    let difference = |row: Vec<Q>, n: usize| {
        let scale = Q::from_integer(n.into());
        (0..=row.len())
            .map(|i| {
                (i.checked_sub(1)
                    .and_then(|j| row.get(j))
                    .cloned()
                    .unwrap_or_default()
                    - row.get(i).cloned().unwrap_or_default())
                    * &scale
            })
            .collect()
    };
    Some([
        basis(degree, &t),
        difference(basis(degree - 1, &t), degree),
        difference(difference(basis(degree - 2, &t), degree - 1), degree),
    ])
}

pub(super) fn exceeds(s: &Surface, uv: [f64; 2], cap: f64) -> Option<[f64; 2]> {
    if s.periodic_u || s.periodic_v {
        return None;
    }
    let u = basis_jets(s.degree_u, &s.knots_u, uv[0])?;
    let v = basis_jets(s.degree_v, &s.knots_v, uv[1])?;
    let mut jets: [[Q; 4]; 6] = from_fn(|_| from_fn(|_| Q::zero()));
    for (i, row) in s.control_points.iter().enumerate() {
        for (j, p) in row.iter().enumerate() {
            let w = Q::from_float(s.weights[i][j])?;
            let point = [
                Q::from_float(p[0])? * &w,
                Q::from_float(p[1])? * &w,
                Q::from_float(p[2])? * &w,
                w,
            ];
            for (h, (a, b)) in jets
                .iter_mut()
                .zip([(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)])
            {
                let coeff = &u[a][i] * &v[b][j];
                for k in 0..4 {
                    h[k] += &coeff * &point[k];
                }
            }
        }
    }
    let [h, hu, hv, huu, huv, hvv] = jets;
    let w = &h[3];
    if w.is_zero() {
        return None;
    }
    let point: [Q; 3] = from_fn(|i| &h[i] / w);
    let first = |j: &[Q; 4]| -> [Q; 3] { from_fn(|i| (&j[i] - &j[3] * &point[i]) / w) };
    let (a, b) = (first(&hu), first(&hv));
    let normal: [Q; 3] =
        from_fn(|i| &a[(i + 1) % 3] * &b[(i + 2) % 3] - &a[(i + 2) % 3] * &b[(i + 1) % 3]);
    let dot = |x: &[Q; 3], y: &[Q; 3]| -> Q { x.iter().zip(y).map(|(x, y)| x * y).sum() };
    let det = dot(&normal, &normal);
    if det.is_zero() {
        return None;
    }
    let second = |j: &[Q; 4], x: &Q, du: &[Q; 3], y: &Q, dv: &[Q; 3]| {
        dot(
            &normal,
            &from_fn(|i| (&j[i] - &j[3] * &point[i] - x * &du[i] - y * &dv[i]) / w),
        )
    };
    let l = second(&huu, &hu[3], &a, &hu[3], &a);
    let m = second(&huv, &hv[3], &a, &hu[3], &b);
    let n = second(&hvv, &hv[3], &b, &hv[3], &b);
    let mean2 =
        (&l * dot(&b, &b) - &m * dot(&a, &b) * Q::from_integer(2.into()) + &n * dot(&a, &a)).pow(2)
            / (Q::from_integer(4.into()) * det.pow(3));
    let spread = &mean2 - (&l * &n - m.pow(2)) / det.pow(2);
    if spread < Q::zero() {
        return None;
    }
    let product = Q::from_integer(4.into()) * &mean2 * &spread;
    let above = |threshold: f64| -> Option<bool> {
        let gap = Q::from_float(threshold)?.pow(2) - &mean2 - &spread;
        Some(gap < Q::zero() || gap.pow(2) < product)
    };
    if !above(cap)? {
        return None;
    }
    let mut lo = cap;
    let mut hi = cap.max(1.);
    while above(hi)? {
        lo = hi;
        hi *= 2.;
    }
    for _ in 0..48 {
        let mid = lo * 0.5 + hi * 0.5;
        if above(mid)? { lo = mid } else { hi = mid }
    }
    (lo > cap).then_some([lo, hi])
}
