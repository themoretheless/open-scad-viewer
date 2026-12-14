//! A single cell for an offset with highly correlated normal and displacement.
//! E/W = candidate - source, N/W³ = Su × Sv in unit Bezier coordinates.
//! W is positive. If E·N has the requested sign, the two unit directions
//! make an acute angle, so their chord is at most twice its sine. Thus
//!
//! |E/W - d n| ≤ ||E|² - d²W²| / (W² |d|)
//!             + 2 |E × N| |E| / (W |E·N|).
//!
//! Form the residual polynomials BEFORE taking absolute values. In particular
//! a circular arc can rotate through a quadrant without a tiny-cell march.
use super::*;
use crate::numerics::bernstein_tensor::{Net, minus, product};

type VectorNet = [Net; 3];
fn dot(a: &VectorNet, b: &VectorNet) -> Result<Net> {
    let mut net = product(&a[0], &b[0])?;
    for k in 1..3 {
        for (row, r) in net.iter_mut().zip(product(&a[k], &b[k])?) {
            for (x, y) in row.iter_mut().zip(r) {
                *x = x.add(y)?;
            }
        }
    }
    Ok(net)
}
fn peak(net: &Net) -> I {
    I::point(
        net.iter()
            .flatten()
            .map(|x| x.lo.abs().max(x.hi.abs()))
            .fold(0., f64::max),
    )
}
fn eligible(s: &Surface) -> bool {
    let axis = |p: usize, n: usize, k: &[f64]| {
        (1..=4).contains(&p)
            && p + 1 == n
            && k[..n].iter().all(|t| *t == k[0])
            && k[n..].iter().all(|t| *t == k[n])
    };
    !s.periodic_u
        && !s.periodic_v
        && axis(s.degree_u, s.control_points.len(), &s.knots_u)
        && axis(s.degree_v, s.control_points[0].len(), &s.knots_v)
}

pub(super) fn bound(s: &Surface, cap: &Surface, d: f64) -> Result<Option<f64>> {
    if d == 0. || !eligible(s) {
        return Ok(None);
    }
    let w = s
        .weights
        .iter()
        .map(|r| r.iter().copied().map(I::point).collect())
        .collect::<Net>();
    let low = I::point(
        s.weights
            .iter()
            .flatten()
            .copied()
            .fold(f64::INFINITY, f64::min),
    );
    let mut e: VectorNet = std::array::from_fn(|_| w.clone());
    for (i, r) in w.iter().enumerate() {
        for (j, &weight) in r.iter().enumerate() {
            for (k, component) in e.iter_mut().enumerate() {
                component[i][j] = I::point(cap.control_points[i][j][k])
                    .sub(I::point(s.control_points[i][j][k]))?
                    .mul(weight)?;
            }
        }
    }
    let raw = crate::surface_regularity::bernstein::normals(s)?;
    let n: VectorNet = std::array::from_fn(|k| {
        raw.iter()
            .map(|r| r.iter().map(|x| x[k]).collect())
            .collect()
    });
    let signed = dot(&e, &n)?
        .into_iter()
        .flatten()
        .map(|x| if d > 0. { x.lo } else { -x.hi })
        .fold(f64::INFINITY, f64::min);
    if signed <= 0. {
        return Ok(None);
    }
    let mut target = product(&w, &w)?;
    let d2 = I::point(d).mul(I::point(d))?;
    for x in target.iter_mut().flatten() {
        *x = x.mul(d2)?;
    }
    let radial = peak(&minus(dot(&e, &e)?, target)?).div(low.mul(low)?.mul(I::point(d.abs()))?)?;
    let mut cross = I::point(0.);
    let mut magnitude = I::point(0.);
    for k in 0..3 {
        let i = (k + 1) % 3;
        let j = (k + 2) % 3;
        magnitude = magnitude.add(peak(&e[k]))?;
        cross = cross.add(peak(&minus(
            product(&e[i], &n[j])?,
            product(&e[j], &n[i])?,
        )?))?;
    }
    let angle = I::point(2.)
        .mul(cross)?
        .mul(magnitude)?
        .div(low.mul(I::point(signed))?)?;
    Ok(Some(radial.add(angle)?.hi))
}
