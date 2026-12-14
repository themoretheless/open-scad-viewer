//! On a span adjacent to a discriminant zero, set x = a + (b-a)t².
//! Factoring t^(2m) from D regularizes the square root. Any nonzero
//! discarded terms (the isolator midpoint need not be the root) are
//! included in the proof, as is the motion of the clock itself.
use super::*;
use crate::analytic_ss::partition::{product, scale, square};

pub(super) struct Interval {
    pub lo: Q,
    pub hi: Q,
    pub orders: [usize; 2],
    pub uncertainty: Q,
}

impl Interval {
    pub fn split(self) -> [Self; 2] {
        let mid = (&self.lo + &self.hi) / Q::from_integer(2.into());
        [
            Self {
                lo: self.lo,
                hi: mid.clone(),
                orders: [self.orders[0], 0],
                uncertainty: self.uncertainty.clone(),
            },
            Self {
                lo: mid,
                hi: self.hi,
                orders: [0, self.orders[1]],
                uncertainty: self.uncertainty,
            },
        ]
    }
}

use storage::Piece;
pub(super) struct Bounds {
    min: Q,
    speed_d: Q,
    speed_smooth: Q,
    degree: usize,
}

fn compose(p: &[Q], x: &[Q]) -> Poly {
    let mut iter = p.iter().rev().skip_while(|a| a.is_zero());
    let Some(a) = iter.next() else {
        return vec![Q::zero()];
    };
    iter.fold(vec![a.clone()], |acc, c| {
        let mut r = product(&acc, x);
        r[0] += c;
        r
    })
}

// The sampled square roots propose a polynomial. Only exact, whole-span
// bounds on the resulting residual decide whether the fit can be used.
fn root(x: &Q, upper: bool) -> Option<Q> {
    if x.is_negative() {
        return None;
    }
    if x.is_zero() {
        return Some(Q::zero());
    }
    let shift = 120 + (x.denom().bits().saturating_sub(x.numer().bits()) / 2) as usize;
    let mut k = ((x.numer() << (2 * shift)) / x.denom()).sqrt();
    if upper {
        k += 1;
    }
    Some(Q::new(k, Q::one().to_integer() << shift))
}

fn interpolate(w: &[Q], end: &Q) -> Option<Poly> {
    const N: usize = 10;
    let mut row = Vec::with_capacity(N + 1);
    for i in 0..N {
        let x = Q::new(i.into(), N.into());
        row.push(root(&value(w, &x), false)?);
    }
    // Use the unfactored residual at t=1. Adjacent arcs then share
    // exactly the same homogeneous endpoint, even after subdivision.
    row.push(root(end, false)?);
    let mut basis = vec![Q::one()];
    let mut p = vec![Q::zero()];
    for k in 0..=N {
        p = plus(&p, &scale(&basis, &row[0]));
        if k == N {
            break;
        }
        for i in 0..N - k {
            row[i] = &row[i + 1] - &row[i];
        }
        basis = product(
            &basis,
            &[
                -Q::new(k.into(), (k + 1).into()),
                Q::new(N.into(), (k + 1).into()),
            ],
        );
    }
    Some(p)
}

fn fit(d: &[Q], m: usize) -> Option<(Poly, Q, Q)> {
    let omitted = d.get(..2 * m)?.iter().map(Signed::abs).sum();
    let w = d.get(2 * m..)?;
    if w.is_empty() {
        return None;
    }
    let mut t = interpolate(w, &value(d, &Q::one()))?;
    let residual = minus(w, &square(&t));
    let rho = equation::bernstein(&residual, residual.len() - 1)
        .into_iter()
        .map(|r| r.abs())
        .max()?;
    let low = equation::bernstein(&t, t.len() - 1).into_iter().min()?;
    // |sqrt(max(W,0)) - T| <= rho/min T for T>0. At a higher
    // order zero use the Holder bound plus a possible sign error.
    let err = if low.is_positive() {
        rho / low
    } else {
        root(&rho, true)? - (&low + &low)
    };
    t.splice(..0, std::iter::repeat_n(Q::zero(), m));
    Some((t, err, omitted))
}

impl Bounds {
    pub fn new(eq: &equation::Equation, center: &[Q]) -> Option<Self> {
        Some(Self {
            min: eq.den.iter().min()?.clone(),
            speed_d: equation::speed(&equation::bernstein(&eq.discriminant, 2 * eq.degree)),
            speed_smooth: equation::speed(center) + equation::speed(&eq.den),
            degree: (2 * (eq.degree + 1)).clamp(12, 25),
        })
    }
    pub fn propose(&self, b: &Builder<'_>, span: &Interval, sign: Ordering) -> Option<Piece> {
        let [left, right] = span.orders;
        if (left > 0 && right > 0) || span.lo >= span.hi {
            return None;
        }
        let m = left.max(right);
        let mut x = if right > 0 {
            vec![span.hi.clone(), &span.lo - &span.hi]
        } else {
            vec![span.lo.clone(), &span.hi - &span.lo]
        };
        if m > 0 {
            x.insert(1, Q::zero());
        }
        let d = compose(&b.eq.discriminant, &x);
        let (t, err, omitted) = fit(&d, m)?;
        // There is a point with the same t in the true interval at
        // distance <= delta. Use 0<=y_true<=1 in the quotient error,
        // and |sqrt(a)-sqrt(b)| <= sqrt(|a-b|) on nonnegative inputs.
        let delta = &span.uncertainty;
        let motion = root(&(delta * &self.speed_d + omitted), true)?;
        let error = delta
            .clone()
            .max((delta * &self.speed_smooth + motion + err) / &self.min);
        let a = compose(&b.den_power, &x);
        let h = compose(&b.eq.center, &x);
        let n = if sign.is_gt() {
            plus(&h, &t)
        } else {
            minus(&h, &t)
        };
        let xw = product(&x, &a);
        if [&xw, &n, &a].iter().any(|p| p.len() > self.degree + 1) {
            return None;
        }
        let controls = |p: &[Q]| equation::bernstein(p, self.degree);
        let mut poles: Vec<_> = controls(&xw)
            .into_iter()
            .zip(controls(&n))
            .zip(controls(&a))
            .map(|((xx, y), w)| [xx, y, w])
            .collect();
        if right > 0 {
            poles.reverse()
        }
        Some(Piece { poles, error })
    }
}
