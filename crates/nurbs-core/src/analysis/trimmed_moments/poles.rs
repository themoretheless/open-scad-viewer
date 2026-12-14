//! Remove a known zero of the Jacobian before taking its square root.
//! If a chart S=X/W collapses along t=0 or t=1, let C(t) interpolate the
//! corresponding constant positions. Then X-CW=f(t)D *exactly*, where f is
//! t, (1-t), or t(1-t). For the other parameter s, S_s=f(t)(D/W)_s.
//! The nonnegative factor can be pulled out of both the area and flux.
//! This also works when the weights vary along a collapsed boundary.
use super::{
    I,
    coefficients::{Checked, Net, intervals},
};
use crate::core::{bounded_rational::Work, exact_curve_arithmetic::Refusal};
use num_rational::BigRational as Q;
use num_traits::Zero;

pub(super) struct Reduced {
    pub factors: [bool; 2],
    /// First index is t. The second parameter s is differentiated.
    pub net: Vec<Vec<[I; 3]>>,
}

pub(super) struct Ends([Option<[Q; 3]>; 2]);

fn size(net: &[Net], axis: usize) -> (usize, usize) {
    if axis == 0 {
        (net.len(), net[0].len())
    } else {
        (net[0].len(), net.len())
    }
}

fn pole(net: &[Net], axis: usize, i: usize, j: usize) -> &[Q] {
    if axis == 0 { &net[i][j] } else { &net[j][i] }
}

/// Test endpoint equality on the original exact Bernstein net. No near-pole
/// tolerance is used, including after a change of integration origin.
pub(super) fn ends(net: &[Net], axis: usize, w: &mut Work) -> Checked<Ends> {
    let (n, m) = size(net, axis);
    let mut out = [None, None];
    'side: for (side, i) in [0, n - 1].into_iter().enumerate() {
        let p = pole(net, axis, i, 0);
        let mut c = std::array::from_fn(|_| Q::zero());
        for k in 0..3 {
            c[k] = w.op(&p[k], &p[3], |a, b| a / b)?;
            for j in 1..m {
                let q = pole(net, axis, i, j);
                if w.op(&c[k], &q[3], |a, b| a * b)? != q[k] {
                    continue 'side;
                }
            }
        }
        out[side] = Some(c);
    }
    Ok(Ends(out))
}

fn divide(c: &mut Net, factors: [bool; 2], w: &mut Work) -> Checked<()> {
    if factors[0] {
        if c[0].iter().any(|x| !x.is_zero()) {
            return Err(Refusal::InvalidOutput);
        }
        c.remove(0);
    }
    if factors[1] {
        for i in 1..c.len() {
            let (a, b) = c.split_at_mut(i);
            for (entry, prev) in b[0].iter_mut().zip(&a[i - 1]) {
                *entry = w.op(entry, prev, |x, y| x + y)?;
            }
        }
        if c.pop().is_none_or(|p| p.iter().any(|x| !x.is_zero())) {
            return Err(Refusal::InvalidOutput);
        }
    }
    Ok(())
}

/// Synthetic division in the power basis. The highest coefficient of C W
/// is retained even when C is constant, avoiding special cases for degree 1.
pub(super) fn reduce(
    net: &[Net],
    axis: usize,
    ends: Ends,
    w: &mut Work,
) -> Checked<Option<Reduced>> {
    let [a, b] = ends.0;
    let factors = [a.is_some(), b.is_some()];
    let Some(c) = a.as_ref().or(b.as_ref()) else {
        return Ok(None);
    };
    let mut slope: [Q; 3] = std::array::from_fn(|_| Q::zero());
    if let Some(end) = &b {
        for k in 0..3 {
            slope[k] = w.op(&end[k], &c[k], |x, y| x - y)?;
        }
    }
    let (n, m) = size(net, axis);
    let mut rows: Vec<_> = (0..n + 1 - usize::from(factors[0]) - usize::from(factors[1]))
        .map(|_| Vec::with_capacity(m))
        .collect();
    for j in 0..m {
        let mut col = vec![vec![Q::zero(); 3]; n + 1];
        for i in 0..n {
            let p = pole(net, axis, i, j);
            for k in 0..3 {
                let b0 = w.op(&p[3], &c[k], |x, y| x * y)?;
                let b1 = w.op(&p[3], &slope[k], |x, y| x * y)?;
                let delta = w.op(&p[k], &b0, |x, y| x - y)?;
                col[i][k] = w.op(&col[i][k], &delta, |x, y| x + y)?;
                col[i + 1][k] = -b1;
            }
        }
        divide(&mut col, factors, w)?;
        for (r, p) in rows.iter_mut().zip(col) {
            r.push(intervals(p, w)?);
        }
    }
    Ok(Some(Reduced { factors, net: rows }))
}
