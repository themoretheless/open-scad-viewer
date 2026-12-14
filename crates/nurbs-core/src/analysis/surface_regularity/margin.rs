//! Lower bounds for |S_u × S_v| on positive rational B-spline grids.
//! Only exact constant boundary control nets allow pole division. Each
//! original span retains its parameter scale, including after subdivision.
use super::{
    Result, Surface,
    bernstein::{Normals, from_homogeneous, split, varying_axis},
    check,
};
use crate::distance_bounds::Interval as I;

#[derive(Debug, Clone, Copy)]
pub struct NormalMargin {
    /// [minimum U, maximum U, minimum V, maximum V].
    pub collapsed: [bool; 4],
    pub cells: usize,
    /// None means unsupported or unresolved. Zero is returned only for
    /// proven regular open spans with an exact boundary collapse.
    pub lower_bound: Option<f64>,
    /// Divide the area density by t or (1-t) for each collapsed side
    /// of a span, using t in [0,1] on that original span.
    pub reduced_lower_bound: Option<f64>,
}

fn axis(p: usize, n: usize, k: &[f64]) -> Option<Vec<usize>> {
    (1..=5)
        .contains(&p)
        .then(|| (p..n).filter(|&i| k[i] < k[i + 1]).collect())
}

type H = [I; 4];

/// Local B-spline blossom at p-j left ends followed by j right ends.
/// The active knot span is positive and contained in every de Boor
/// denominator. Do not round newly extracted Euclidean control points.
fn extract(row: &mut [H], k: &[f64], last: usize) -> Result<()> {
    let p = row.len() - 1;
    if k[last - p + 1] == k[last] && k[last + 1] == k[last + p] {
        return Ok(());
    }
    let mut work = [[I::point(0.); 4]; 6];
    let mut out = work;
    for (j, value) in out[..=p].iter_mut().enumerate() {
        work[..=p].copy_from_slice(row);
        for r in 1..=p {
            let t = k[last + usize::from(r > p - j)];
            for b in (r..=p).rev() {
                let a = k[last - p + b];
                let z = k[last + 1 + b - r];
                if t == a {
                    work[b] = work[b - 1];
                } else if t != z {
                    let w = I::point(t)
                        .sub(I::point(a))?
                        .div(I::point(z).sub(I::point(a))?)?;
                    let l = I::point(1.).sub(w)?;
                    for d in 0..4 {
                        work[b][d] = work[b - 1][d].mul(l)?.add(work[b][d].mul(w)?)?;
                    }
                }
            }
        }
        *value = work[p];
    }
    row.copy_from_slice(&out[..=p]);
    Ok(())
}

fn patch(s: &Surface, i: usize, j: usize) -> Result<(Normals, I)> {
    let (p, q) = (s.degree_u, s.degree_v);
    let origin = &s.control_points[i - p][j - q];
    let mut h = [[[I::point(0.); 4]; 6]; 6];
    let mut max_w = 0_f64;
    for (u, row) in h[..=p].iter_mut().enumerate() {
        for (v, value) in row[..=q].iter_mut().enumerate() {
            let xyz = &s.control_points[i - p + u][j - q + v];
            let w = s.weights[i - p + u][j - q + v];
            max_w = max_w.max(w);
            value[3] = I::point(w);
            for d in 0..3 {
                value[d] = I::point(xyz[d]).sub(I::point(origin[d]))?.mul(value[3])?;
            }
        }
        extract(&mut row[..=q], &s.knots_v, j)?;
    }
    for v in 0..=q {
        let mut col = h.map(|r| r[v]);
        extract(&mut col[..=p], &s.knots_u, i)?;
        for u in 0..=p {
            h[u][v] = col[u];
        }
    }
    let channel = |d: usize| {
        h[..=p]
            .iter()
            .map(|r| r[..=q].iter().map(|x| x[d]).collect())
            .collect()
    };
    // All basis functions are nonnegative and sum to one.
    Ok((
        from_homogeneous(&std::array::from_fn(channel), &channel(3))?,
        I::point(max_w),
    ))
}

// If a constant edge is at t=0, N(0,s)=0 exactly in real arithmetic.
// B_i^n(t)/t = n/i B_(i-1)^(n-1)(t). Use the symmetric identity at t=1.
// No test against the rounded interval of a nominally zero coefficient.
fn divide(net: &mut Normals, side: usize) -> Result<()> {
    let axis = side / 2;
    let low = side.is_multiple_of(2);
    let n = if axis == 0 {
        net.len() - 1
    } else {
        net[0].len() - 1
    };
    if axis == 0 {
        net.remove(if low { 0 } else { n });
    } else {
        for row in &mut *net {
            row.remove(if low { 0 } else { n });
        }
    }
    for (i, row) in net.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            let k = if axis == 0 { i } else { j };
            let divisor = if low { k + 1 } else { n - k };
            let factor = I::point(n as f64).div(I::point(divisor as f64))?;
            for c in p {
                *c = c.mul(factor)?;
            }
        }
    }
    Ok(())
}

fn component_bound(net: &Normals) -> f64 {
    let mut bound = 0_f64;
    for k in 0..3 {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for p in net.iter().flatten() {
            lo = lo.min(p[k].lo);
            hi = hi.max(p[k].hi);
        }
        bound = bound.max(lo).max(-hi);
    }
    bound
}

/// Certify spanwise immersion away from collapsed chart sides. This is a
/// local differential test and does not imply global injectivity, or
/// continuity of derivatives across a join.
pub fn normal_margin(s: &Surface, max_cells: usize) -> Result<NormalMargin> {
    s.validate()?;
    check(
        (1..=100_000).contains(&max_cells),
        "Normal margin requires 1..100000 cells",
    )?;
    check(
        s.control_points.iter().flatten().all(|x| x.len() == 3)
            && s.weights.iter().flatten().all(|w| *w > 0.),
        "Normal margin requires a positive rational 3D surface",
    )?;
    let cp = &s.control_points;
    let (nu, nv) = (cp.len(), cp[0].len());
    let mut out = NormalMargin {
        collapsed: [false; 4],
        cells: 0,
        lower_bound: None,
        reduced_lower_bound: None,
    };
    let (Some(us), Some(vs)) = (
        axis(s.degree_u, nu, &s.knots_u),
        axis(s.degree_v, nv, &s.knots_v),
    ) else {
        return Ok(out);
    };
    let u = |i: usize| cp[i].iter().all(|x| *x == cp[i][0]);
    let v = |j: usize| cp.iter().all(|r| r[j] == cp[0][j]);
    // At a clamped end only the outermost control line participates.
    // Periodic axes have no chart pole to remove.
    out.collapsed = [
        !s.periodic_u && s.knots_u[0] == s.knots_u[s.degree_u] && u(0),
        !s.periodic_u && s.knots_u[nu + s.degree_u] == s.knots_u[nu] && u(nu - 1),
        !s.periodic_v && s.knots_v[0] == s.knots_v[s.degree_v] && v(0),
        !s.periodic_v && s.knots_v[nv + s.degree_v] == s.knots_v[nv] && v(nv - 1),
    ];
    if us.len().saturating_mul(vs.len()) > max_cells {
        return Ok(out);
    }
    let mut lower = f64::INFINITY;
    for &i in &us {
        for &j in &vs {
            if out.cells == max_cells {
                return Ok(out);
            }
            out.cells += 1;
            let (mut net, w) = patch(s, i, j)?;
            let ends = [i == s.degree_u, i + 1 == nu, j == s.degree_v, j + 1 == nv];
            for (side, end) in ends.into_iter().enumerate() {
                if end && out.collapsed[side] {
                    if (side < 2 && net.len() < 2) || (side >= 2 && net[0].len() < 2) {
                        return Ok(out);
                    }
                    divide(&mut net, side)?;
                }
            }
            let du = I::point(s.knots_u[i + 1]).sub(I::point(s.knots_u[i]))?;
            let dv = I::point(s.knots_v[j + 1]).sub(I::point(s.knots_v[j]))?;
            let denominator = w.mul(w)?.mul(w)?.mul(du)?.mul(dv)?;
            let mut pending = vec![(net, 0)];
            while let Some((net, depth)) = pending.pop() {
                let value = component_bound(&net);
                if value > 0. {
                    let limit = I::point(value).div(denominator)?.lo;
                    if limit <= 0. || !limit.is_finite() {
                        return Ok(out);
                    }
                    lower = lower.min(limit);
                } else {
                    if depth >= 48 || out.cells + 2 > max_cells {
                        return Ok(out);
                    }
                    let axis = varying_axis(&net, depth % 2);
                    let (a, b) = split(net, axis)?;
                    pending.push((b, depth + 1));
                    pending.push((a, depth + 1));
                    out.cells += 2;
                }
            }
        }
    }
    if lower > 0. && lower.is_finite() {
        out.reduced_lower_bound = Some(lower);
        out.lower_bound = Some(if out.collapsed.contains(&true) {
            0.
        } else {
            lower
        });
    }
    Ok(out)
}
