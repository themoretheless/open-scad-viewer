//! One original knot cell at a time. Refinement, translation to the
//! integration origin and conversion to power coefficients happen in Q.
use super::{
    I,
    integrand::{Chart, Strip},
    jet::ZERO,
};
use crate::{
    core::exact_surface_crop::crop,
    core::{bounded_rational::Work, exact_curve_arithmetic::Refusal},
    surface::Surface,
};
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};

pub(super) type Checked<T> = std::result::Result<T, Refusal>;
pub(super) type Net = Vec<Vec<Q>>;

fn interval(q: &Q, w: &mut Work) -> Checked<I> {
    if q.is_zero() {
        return Ok(ZERO);
    }
    let x = q
        .to_f64()
        .filter(|x| x.is_finite())
        .ok_or(Refusal::NotRepresentable)?;
    let v = w.lift(x)?;
    let lo = if v > *q { x.next_down() } else { x };
    let hi = if v < *q { x.next_up() } else { x };
    if !lo.is_finite() || !hi.is_finite() || w.lift(lo)? > *q || w.lift(hi)? < *q {
        return Err(Refusal::NotRepresentable);
    }
    Ok(I { lo, hi })
}
pub(super) fn intervals<const N: usize>(row: Vec<Q>, w: &mut Work) -> Checked<[I; N]> {
    if row.len() != N {
        return Err(Refusal::InvalidOutput);
    }
    let mut out = [ZERO; N];
    for (x, c) in out.iter_mut().zip(row) {
        *x = interval(&c, w)?;
    }
    Ok(out)
}
fn normalize<'a>(poles: impl Iterator<Item = &'a mut Vec<Q>>, w: &mut Work) -> Checked<I> {
    let poles: Vec<_> = poles.collect();
    let mut lo: Option<Q> = None;
    let mut hi = Q::zero();
    for p in &poles {
        let v = p.last().ok_or(Refusal::InvalidOutput)?;
        if v <= &Q::zero() {
            return Err(Refusal::NonPositiveWeights);
        }
        if lo.as_ref().is_none_or(|x| x > v) {
            lo = Some(v.clone());
        }
        if &hi < v {
            hi = v.clone();
        }
    }
    for p in poles {
        for x in p {
            *x = w.op(x, &hi, |a, b| a / b)?;
        }
    }
    let m = w.op(&lo.ok_or(Refusal::InvalidOutput)?, &hi, |a, b| a / b)?;
    let lower = interval(&m, w)?.lo;
    if lower <= 0. {
        return Err(Refusal::NotRepresentable);
    }
    Ok(I { lo: lower, hi: 1. })
}

/// Bernstein to monomial coefficients via forward differences. No rounded
/// derivative is ever reused in an enclosing Taylor recurrence.
fn power(p: &mut Net, w: &mut Work) -> Checked<()> {
    let degree = p.len() - 1;
    for i in 1..=degree {
        for j in (i..=degree).rev() {
            let (a, b) = p.split_at_mut(j);
            for (x, y) in b[0].iter_mut().zip(&a[j - 1]) {
                *x = w.op(x, y, |s, t| s - t)?;
            }
        }
    }
    // Binomial scaling follows all differences, including those of the
    // two coordinates that share this homogeneous gauge.
    let mut binomial = 1usize;
    for (i, row) in p.iter_mut().enumerate().skip(1) {
        binomial = binomial * (degree + 1 - i) / i;
        let c = Q::from_integer(binomial.into());
        for x in row {
            *x = w.op(x, &c, |a, b| a * b)?;
        }
    }
    Ok(())
}

pub(super) fn chart(
    s: &Surface,
    domain: [f64; 4],
    reversed: bool,
    origin: &[Q; 3],
    w: &mut Work,
) -> Checked<Chart> {
    let (mut net, _, _) = crop(s, domain, w)?;
    if net.len() != s.degree_u + 1 || net.iter().any(|row| row.len() != s.degree_v + 1) {
        return Err(Refusal::InvalidOutput);
    }
    for p in net.iter_mut().flatten() {
        for k in 0..3 {
            let translate = w.op(&p[3], &origin[k], |a, b| a * b)?;
            p[k] = w.op(&p[k], &translate, |a, b| a - b)?;
        }
    }
    super::gauge::simplify(&mut net, w)?;
    let weights = normalize(net.iter_mut().flatten(), w)?;
    let u = super::poles::ends(&net, 0, w)?;
    let v = super::poles::ends(&net, 1, w)?;
    for row in &mut net {
        power(row, w)?;
    }
    for j in 0..net[0].len() {
        let mut col = net
            .iter_mut()
            .map(|row| std::mem::take(&mut row[j]))
            .collect();
        power(&mut col, w)?;
        for (row, pole) in net.iter_mut().zip(col) {
            row[j] = pole;
        }
    }
    let reduced = [
        super::poles::reduce(&net, 0, u, w)?,
        super::poles::reduce(&net, 1, v, w)?,
    ];
    let net = net
        .into_iter()
        .map(|row| row.into_iter().map(|p| intervals(p, w)).collect())
        .collect::<Checked<_>>()?;
    let mut chart = Chart {
        area: None,
        reduced,
        net,
        weights,
        reversed,
    };
    chart.area = super::jacobian::Area::prepare(&chart).ok().flatten();
    Ok(chart)
}

pub(super) fn strip(
    chart: usize,
    mut path: Net,
    domain: [[&Q; 2]; 2],
    full: bool,
    clipped: bool,
    w: &mut Work,
) -> Checked<Strip> {
    let weights = normalize(path.iter_mut(), w)?;
    for (k, [a, b]) in domain.into_iter().enumerate() {
        let len = w.op(b, a, |s, t| s - t)?;
        for p in &mut path {
            if k == 0 && full {
                p[k] = p[2].clone();
            } else {
                let offset = w.op(&p[2], a, |s, t| s * t)?;
                let q = w.op(&p[k], &offset, |s, t| s - t)?;
                p[k] = w.op(&q, &len, |s, t| s / t)?;
            }
        }
    }
    power(&mut path, w)?;
    let path = path
        .into_iter()
        .map(|p| intervals(p, w))
        .collect::<Checked<_>>()?;
    Ok(Strip {
        chart,
        path,
        weights,
        clipped,
    })
}
