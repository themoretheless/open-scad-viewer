//! Exact signs before rendering the rounded section geometry. No normalized
//! binary64 vector, length or distance band participates in classification.
use super::{Result, invalid};
pub(super) use num_rational::BigRational as Q;
use num_traits::ToPrimitive;
pub(super) use num_traits::{Signed, Zero};
pub(super) use std::cmp::Ordering::{self, Equal, Greater, Less};
pub(super) type V = [Q; 3];

pub(super) fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| invalid("Analytic parameters must be finite"))
}
pub(super) fn v(x: [f64; 3]) -> Result<V> {
    Ok([q(x[0])?, q(x[1])?, q(x[2])?])
}
pub(super) fn diff(a: &V, b: &V) -> V {
    std::array::from_fn(|k| &a[k] - &b[k])
}
pub(super) fn project(a: &V, b: &V) -> Q {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
pub(super) fn sq(x: &Q) -> Q {
    x * x
}
pub(super) fn twice(x: &Q) -> Q {
    x + x
}
pub(super) fn real(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|z| z.is_finite() && (*z != 0. || x.is_zero()))
        .ok_or_else(|| invalid("Analytic section is outside binary64 range"))
}
pub(super) fn point(x: &V) -> Result<[f64; 3]> {
    Ok([real(&x[0])?, real(&x[1])?, real(&x[2])?])
}
pub(super) fn sign(x: &Q) -> Ordering {
    x.cmp(&Q::zero())
}
pub(super) fn combine(a: Ordering, b: Ordering, squares: impl FnOnce() -> Ordering) -> Ordering {
    match (a, b) {
        (Equal, s) => s,
        (s, Equal) => s,
        (Less, Greater) => squares().reverse(),
        (Greater, Less) => squares(),
        _ => a,
    }
}
/// Exact sign of a + b sqrt(u), for u >= 0.
pub(super) fn binomial(a: &Q, b: &Q, u: &Q) -> Ordering {
    debug_assert!(!u.is_negative());
    if u.is_zero() {
        return sign(a);
    }
    combine(sign(a), sign(b), || sq(a).cmp(&(sq(b) * u)))
}
/// Exact sign of a + b sqrt(u) + c sqrt(v). Squaring is sound only after
/// determining the signs of the terms on the two sides.
pub(super) fn trinomial(a: &Q, b: &Q, u: &Q, c: &Q, v: &Q) -> Ordering {
    debug_assert!(!v.is_negative());
    let left = binomial(a, b, u);
    if v.is_zero() {
        return left;
    }
    combine(left, sign(c), || {
        binomial(&(sq(a) + sq(b) * u - sq(c) * v), &(twice(a) * b), u)
    })
}
/// Evaluate a + b sqrt(u) without cancellation at an almost double root.
pub(super) fn render(a: &Q, b: &Q, u: &Q) -> Result<f64> {
    if u.is_zero() || b.is_zero() {
        return real(a);
    }
    let left = real(a)?;
    let right = real(b)? * real(u)?.sqrt();
    let x = if (left < 0. && right > 0.) || (left > 0. && right < 0.) {
        real(&(sq(a) - sq(b) * u))? / (left - right)
    } else {
        left + right
    };
    if x.is_finite() && (x != 0. || binomial(a, b, u) == Equal) {
        Ok(x)
    } else {
        Err(invalid(
            "A section coordinate cannot be represented at this scale",
        ))
    }
}

/// Squared length and unnormalised projection preserve exact axis relations.
pub(super) struct Projection {
    pub axis: V,
    pub length2: Q,
    pub along: Q,
    pub radial: V,
    pub radial2: Q,
}
impl Projection {
    pub fn new(axis: [f64; 3], delta: &V) -> Result<Self> {
        let axis = v(axis)?;
        let length2 = project(&axis, &axis);
        if length2.is_zero() {
            return Err(invalid("Expected a nonzero axis"));
        }
        let along = project(delta, &axis);
        let radial = std::array::from_fn(|i| &delta[i] - &axis[i] * &along / &length2);
        let radial2 = project(&radial, &radial);
        Ok(Self {
            axis,
            length2,
            along,
            radial,
            radial2,
        })
    }
    /// Axial station of the projection is scale * sqrt(length2).
    pub fn scale(&self) -> Q {
        &self.along / &self.length2
    }
    pub fn station(&self) -> Result<f64> {
        render(&Q::zero(), &self.scale(), &self.length2)
    }
    pub fn foot(&self, origin: &V) -> Result<[f64; 3]> {
        point(&std::array::from_fn(|i| {
            &origin[i] + &self.axis[i] * self.scale()
        }))
    }
}

/// Round sqrt(x), allowing a finite square root even if x underflows or
/// overflows binary64. An even shift makes the final scaling exact.
pub(super) fn root(x: &Q) -> Result<f64> {
    if x.is_zero() {
        return Ok(0.);
    }
    if x.is_negative() {
        return Err(invalid("Negative squared distance"));
    }
    let shift = (x.numer().bits() as i64 - x.denom().bits() as i64).div_euclid(2);
    if !(-1075..=1024).contains(&shift) {
        return Err(invalid("Distance is outside binary64 range"));
    }
    let k = shift.clamp(-1074, 1023) as i32;
    let y = if k > 0 {
        Q::new(x.numer().clone(), x.denom() << ((2 * k) as usize))
    } else {
        Q::new(x.numer() << ((-2 * k) as usize), x.denom().clone())
    };
    let factor = if k < -1022 {
        f64::from_bits(1u64 << ((k + 1074) as u32))
    } else {
        f64::from_bits(((k + 1023) as u64) << 52)
    };
    let z = real(&y)?.sqrt() * factor;
    if z.is_finite() && z > 0. {
        Ok(z)
    } else {
        Err(invalid("Distance is outside binary64 range"))
    }
}
