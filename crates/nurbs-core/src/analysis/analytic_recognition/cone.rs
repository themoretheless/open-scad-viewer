//! For a linear family of generators the usual implicit denominator
//! vanishes at the apex. Close the proof with a fan from a bounded pole
//! to the opposite regular edge, in either parameter direction.
use super::{Poly, along, square_norm};

fn regular(d: &[Poly; 3], w: &Poly, axis: [f64; 3], angle: f64) -> Option<f64> {
    let a = along(d, axis);
    let h_min = a.min_lower() / w.max_upper();
    let w_min = w.min_lower();
    if !(h_min > 0. && w_min > 0.) {
        return None;
    }
    let (s, c) = angle.sin_cos();
    let a2 = a.mul(&a);
    let rho2 = square_norm(d).lin(1., &a2, -1.);
    let g = rho2.lin(c * c, &a2, -s * s);
    let e = g.abs_max() / (w_min * w_min * h_min * s);
    e.is_finite().then_some(e)
}

fn edge(p: &Poly, axis: usize, end: usize) -> Poly {
    let n = if axis == 0 { p.q } else { p.p };
    let select = |v: &[f64]| {
        (0..=n)
            .map(|i| {
                v[if axis == 0 {
                    p.at(end, i)
                } else {
                    p.at(i, end)
                }]
            })
            .collect()
    };
    Poly {
        p: n,
        q: 0,
        c: select(&p.c),
        m: select(&p.m),
    }
}

pub(super) fn bound(d: &[Poly; 3], w: &Poly, axis: [f64; 3], angle: f64) -> Option<f64> {
    let mut best = regular(d, w, axis, angle).unwrap_or(f64::INFINITY);
    for (dir, degree) in [w.p, w.q].into_iter().enumerate() {
        if degree != 1 {
            continue;
        }
        for near in 0..=1 {
            let weight = edge(w, dir, near).min_lower();
            if weight <= 0. {
                continue;
            }
            let pole = d
                .iter()
                .map(|p| edge(p, dir, near).abs_max() / weight)
                .sum::<f64>();
            if pole >= best || !pole.is_finite() {
                continue;
            }
            let rim = std::array::from_fn(|k| edge(&d[k], dir, 1 - near));
            if let Some(error) = regular(&rim, &edge(w, dir, 1 - near), axis, angle) {
                // With positive weights, a point between endpoints is a
                // convex combination of them, possibly on a rational clock.
                // Use those same coefficients between the apex and the
                // projected rim. That entire segment lies on one nappe.
                best = best.min(pole.max(error));
            }
        }
    }
    best.is_finite().then_some(best)
}
