//! Whole rational normal numerator in the ORIGINAL tensor Bernstein basis.
//! W>0, so W(Hu x Hv) - Wv(Hu x H) - Wu(H x Hv) vanishes exactly
//! where Su x Sv does. Derivatives here use normalized positive span axes.
use super::*;
use crate::distance_bounds::Interval as I;
use crate::numerics::bernstein_tensor::{Net, derivative, minus, product};
pub(super) type Normals = Vec<Vec<[I; 3]>>;
fn cross(a: &[Net; 3], b: &[Net; 3], k: usize) -> Result<Net> {
    let i = (k + 1) % 3;
    let j = (k + 2) % 3;
    minus(product(&a[i], &b[j])?, product(&a[j], &b[i])?)
}
pub(crate) fn normals(s: &Surface) -> Result<Normals> {
    let mut w = vec![vec![I::point(0.); s.degree_v + 1]; s.degree_u + 1];
    let mut h: [Net; 3] = std::array::from_fn(|_| w.clone());
    let origin = &s.control_points[0][0];
    for u in 0..w.len() {
        for v in 0..w[0].len() {
            w[u][v] = I::point(s.weights[u][v]);
            for k in 0..3 {
                h[k][u][v] = I::point(s.control_points[u][v][k])
                    .sub(I::point(origin[k]))?
                    .mul(w[u][v])?;
            }
        }
    }
    from_homogeneous(&h, &w)
}

pub(super) fn from_homogeneous(h: &[Net; 3], w: &Net) -> Result<Normals> {
    let hu = [
        derivative(&h[0], 0)?,
        derivative(&h[1], 0)?,
        derivative(&h[2], 0)?,
    ];
    let hv = [
        derivative(&h[0], 1)?,
        derivative(&h[1], 1)?,
        derivative(&h[2], 1)?,
    ];
    let wu = derivative(w, 0)?;
    let wv = derivative(w, 1)?;
    let mut out = vec![vec![[I::point(0.); 3]; 3 * (w[0].len() - 1)]; 3 * (w.len() - 1)];
    for k in 0..3 {
        let first = product(&cross(&hu, &hv, k)?, w)?;
        let second = product(&cross(&hu, h, k)?, &wv)?;
        let third = product(&cross(h, &hv, k)?, &wu)?;
        let net = minus(minus(first, second)?, third)?;
        for u in 0..out.len() {
            for v in 0..out[0].len() {
                out[u][v][k] = net[u][v];
            }
        }
    }
    Ok(out)
}
fn split_line(mut a: Vec<[I; 3]>) -> Result<(Vec<[I; 3]>, Vec<[I; 3]>)> {
    let mut left = vec![a[0]];
    let mut right = vec![*a.last().unwrap()];
    for n in (1..a.len()).rev() {
        for i in 0..n {
            for k in 0..3 {
                a[i][k] = a[i][k].add(a[i + 1][k])?.mul(I::point(0.5))?;
            }
        }
        left.push(a[0]);
        right.push(a[n - 1]);
    }
    right.reverse();
    Ok((left, right))
}
pub(super) fn split(a: Normals, axis: usize) -> Result<(Normals, Normals)> {
    let mut left = a.clone();
    let mut right = a.clone();
    if axis == 0 {
        for v in 0..a[0].len() {
            let (l, r) = split_line(a.iter().map(|row| row[v]).collect())?;
            for u in 0..a.len() {
                left[u][v] = l[u];
                right[u][v] = r[u];
            }
        }
    } else {
        for u in 0..a.len() {
            let (l, r) = split_line(a[u].clone())?;
            left[u] = l;
            right[u] = r;
        }
    }
    Ok((left, right))
}
// This only proposes a split: the same full outward normal cover supplies
// admission. Avoid duplicating nearly identical cells along a constant source
// direction. Scores may be rounded; no sign or rank is inferred from them.
pub(super) fn varying_axis(net: &Normals, fallback: usize) -> usize {
    let mut scores = [0_f64; 2];
    for axis in 0..2 {
        let lines = if axis == 0 { net[0].len() } else { net.len() };
        let count = if axis == 0 { net.len() } else { net[0].len() };
        for line in 0..lines {
            for k in 0..3 {
                let mut range = [f64::INFINITY, f64::NEG_INFINITY];
                for i in 0..count {
                    let n = if axis == 0 {
                        net[i][line][k]
                    } else {
                        net[line][i][k]
                    };
                    let mid = 0.5 * n.lo + 0.5 * n.hi;
                    if !mid.is_finite() {
                        return fallback;
                    }
                    range[0] = range[0].min(mid);
                    range[1] = range[1].max(mid);
                }
                scores[axis] = scores[axis].max(range[1] - range[0]);
            }
        }
    }
    if !scores.iter().all(|v| v.is_finite()) || scores[0] == scores[1] {
        fallback
    } else {
        usize::from(scores[1] > scores[0])
    }
}

/// Only literal single Bezier patches of bounded degree use this finite
/// coefficient path. Other bases keep the original generic jet verifier.
pub(super) fn inspect(s: &Surface, max: usize) -> Result<Option<Report>> {
    let bezier = |p: usize, n: usize, k: &[f64]| {
        n == p + 1
            && k.len() == 2 * n
            && k[..n].iter().all(|x| *x == k[0])
            && k[n..].iter().all(|x| *x == k[n])
    };
    if s.periodic_u
        || s.periodic_v
        || s.degree_u > 5
        || s.degree_v > 5
        || !bezier(s.degree_u, s.control_points.len(), &s.knots_u)
        || !bezier(s.degree_v, s.control_points[0].len(), &s.knots_v)
    {
        return Ok(None);
    }
    let domain = [
        [s.knots_u[s.degree_u], s.knots_u[s.degree_u + 1]],
        [s.knots_v[s.degree_v], s.knots_v[s.degree_v + 1]],
    ];
    // Coefficients split at exact dyadic half parameters. Keep their parameter
    // labels normalized too; rounded natural-domain midpoints need not be the
    // same half. The unchanged ceilings (100 total, at most 50 per axis) and exact
    // midpoint test bound refinement; unsupported intervals stay unresolved.
    let mut pending = vec![(normals(s)?, [[0., 1.]; 2], [0usize; 2])];
    let mut out = Report {
        spanwise_regular: false,
        interior_basis_c1: true,
        unresolved: Vec::new(),
        cells: 1,
        proven_cells: 0,
    };
    while let Some((net, normalized, depths)) = pending.pop() {
        let depth = depths[0] + depths[1];
        let separated = (0..3).any(|k| {
            net.iter().flatten().all(|x| x[k].lo > 0.) || net.iter().flatten().all(|x| x[k].hi < 0.)
        });
        if separated {
            out.proven_cells += 1;
            continue;
        }
        let proposed = varying_axis(&net, depth % 2);
        let axis = if depths[proposed] < 50 {
            proposed
        } else {
            1 - proposed
        };
        let [a, b] = normalized[axis];
        let m = a * 0.5 + b * 0.5;
        let exact_mid = crate::exact_curve_segments::exact_mul(a, 0.5)
            .zip(crate::exact_curve_segments::exact_mul(b, 0.5))
            .and_then(|(x, y)| crate::exact_curve_segments::exact_add(x, y))
            == Some(m);
        if out.cells + 2 > max || depth >= 100 || !exact_mid || !(a < m && m < b) {
            let mut unresolved = domain;
            for k in 0..2 {
                let width = I::point(domain[k][1]).sub(I::point(domain[k][0]))?;
                let lo = I::point(domain[k][0]).add(width.mul(I::point(normalized[k][0]))?)?;
                let hi = I::point(domain[k][0]).add(width.mul(I::point(normalized[k][1]))?)?;
                unresolved[k] = [lo.lo.max(domain[k][0]), hi.hi.min(domain[k][1])];
            }
            out.unresolved.push(UnresolvedCell { domain: unresolved });
            continue;
        }
        let (left, right) = split(net, axis)?;
        let mut l = normalized;
        let mut r = normalized;
        l[axis] = [a, m];
        r[axis] = [m, b];
        let mut next = depths;
        next[axis] += 1;
        pending.push((right, r, next));
        pending.push((left, l, next));
        out.cells += 2;
    }
    out.spanwise_regular = out.unresolved.is_empty();
    Ok(Some(out))
}
