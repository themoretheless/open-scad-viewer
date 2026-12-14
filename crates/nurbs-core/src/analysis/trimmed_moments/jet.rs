//! Interval Taylor coefficients f^(k)/k! for one independent direction.
//! The other parameter may simultaneously range over an entire interval.
use super::{I, Result, check};

pub(super) const ZERO: I = I { lo: 0., hi: 0. };
pub(super) const ONE: I = I { lo: 1., hi: 1. };

/// Number of coefficients includes the value. N=1 at quadrature nodes.
#[derive(Clone, Copy)]
pub(super) struct Jet<const N: usize>(pub [I; N]);

fn product(a: I, b: I) -> Result<I> {
    if a == ZERO || b == ZERO {
        Ok(ZERO)
    } else if a == ONE {
        Ok(b)
    } else if b == ONE {
        Ok(a)
    } else {
        a.mul(b)
    }
}
fn add(a: I, b: I) -> Result<I> {
    if a == ZERO {
        Ok(b)
    } else if b == ZERO {
        Ok(a)
    } else {
        a.add(b)
    }
}
fn sub(a: I, b: I) -> Result<I> {
    if b == ZERO { Ok(a) } else { a.sub(b) }
}

impl<const N: usize> Jet<N> {
    pub fn constant(v: I) -> Self {
        let mut x = Self([ZERO; N]);
        x.0[0] = v;
        x
    }
    pub fn variable(v: I, active: bool) -> Self {
        let mut x = Self::constant(v);
        if active && N > 1 {
            x.0[1] = ONE;
        }
        x
    }
    pub fn limit(mut self, b: I) -> Result<Self> {
        let a = self.0[0];
        self.0[0] = I::new(a.lo.max(b.lo), a.hi.min(b.hi))?;
        Ok(self)
    }
    pub fn add(mut self, b: Self) -> Result<Self> {
        for (x, y) in self.0.iter_mut().zip(b.0) {
            *x = add(*x, y)?;
        }
        Ok(self)
    }
    pub fn sub(mut self, b: Self) -> Result<Self> {
        for (x, y) in self.0.iter_mut().zip(b.0) {
            *x = sub(*x, y)?;
        }
        Ok(self)
    }
    pub fn mul(self, b: Self) -> Result<Self> {
        let mut out = Self([ZERO; N]);
        for (i, &a) in self.0.iter().enumerate() {
            if a != ZERO {
                for (value, &q) in out.0[i..].iter_mut().zip(&b.0) {
                    *value = add(*value, product(a, q)?)?;
                }
            }
        }
        Ok(out)
    }
    pub fn div(mut self, b: Self) -> Result<Self> {
        if b.0[0] == ONE && b.0[1..].iter().all(|&x| x == ZERO) {
            return Ok(self);
        }
        check(
            b.0[0].lo > 0.,
            "The rational denominator has no positive lower bound",
        )?;
        for i in 0..N {
            let mut x = self.0[i];
            for j in 1..=i {
                x = sub(x, product(b.0[j], self.0[i - j])?)?;
            }
            self.0[i] = if x == ZERO { ZERO } else { x.div(b.0[0])? };
        }
        Ok(self)
    }
    pub fn sqrt(mut self) -> Result<(Self, bool)> {
        let a = self.0[0];
        check(a.hi >= 0., "Inconsistent squared Jacobian enclosure")?;
        let lo = a.lo.max(0.).sqrt().next_down().max(0.);
        self.0[0] = I::new(lo, a.hi.sqrt().next_up())?;
        if lo == 0. {
            // No derivative claim at a possible pole. The caller can still
            // use the zeroth-order range on this cell, then subdivide it.
            self.0[1..].fill(ZERO);
            return Ok((self, false));
        }
        let twice = self.0[0].add(self.0[0])?;
        for i in 1..N {
            let mut x = self.0[i];
            for j in 1..i {
                x = sub(x, product(self.0[j], self.0[i - j])?)?;
            }
            self.0[i] = if x == ZERO { ZERO } else { x.div(twice)? };
        }
        Ok((self, true))
    }
}

/// Horner evaluation and derivative with respect to the polynomial's
/// argument, independently of the jet direction.
pub(super) fn horner<const N: usize>(
    poly: impl DoubleEndedIterator<Item = I>,
    arg: Jet<N>,
) -> Result<(Jet<N>, Jet<N>)> {
    let mut value = Jet::constant(ZERO);
    let mut deriv = value;
    for term in poly.rev() {
        deriv = deriv.mul(arg)?.add(value)?;
        value = value.mul(arg)?.add(Jet::constant(term))?;
    }
    Ok((value, deriv))
}
