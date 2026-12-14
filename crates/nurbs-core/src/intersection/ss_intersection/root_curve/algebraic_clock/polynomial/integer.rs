//! Positive rescaling for exact Sturm sequences. Clearing denominators
//! and content preserves all signs. In particular the divisor's leading
//! coefficient may be negative, so the pseudo-division multiplier must
//! be its absolute value.
use super::*;
use num_bigint::BigInt;
use num_integer::Integer;

fn reduce(mut p: Vec<BigInt>, w: &mut Work) -> Result<Vec<Q>> {
    let mut content = BigInt::zero();
    for v in &p {
        if content.is_one() {
            break;
        }
        w.charge()?;
        content = content.gcd(v);
    }
    if !content.is_zero() && !content.is_one() {
        for v in &mut p {
            w.charge()?;
            *v /= &content;
        }
    }
    Ok(p.into_iter().map(Q::from_integer).collect())
}

/// If a common denominator would exceed the bit policy, keep the original
/// rational coefficients. Do not reject a legal rational input merely
/// because its integral representative is too large.
pub(super) fn primitive(p: &[Q], w: &mut Work) -> Result<Vec<Q>> {
    if p.iter().all(Q::is_integer) {
        return Ok(p.to_vec());
    }
    let limit = w.limits.max_coefficient_bits;
    let mut d = BigInt::one();
    for c in p {
        w.charge()?;
        d = d.lcm(c.denom());
        if d.bits() > limit {
            return Ok(p.to_vec());
        }
    }
    let mut ints = Vec::with_capacity(p.len());
    for c in p {
        w.charge()?;
        let quotient = &d / c.denom();
        w.charge()?;
        let n = c.numer() * quotient;
        if n.bits() > limit {
            return Ok(p.to_vec());
        }
        ints.push(n);
    }
    reduce(ints, w)
}

pub(super) fn remainder(a: &[Q], b: &[Q], w: &mut Work) -> Result<Option<Vec<Q>>> {
    if !a.iter().chain(b).all(Q::is_integer) {
        return Ok(None);
    }
    let Some(divisor) = b.last().map(Q::numer).filter(|c| !c.is_zero()) else {
        return Err(crate::input("Zero leading coefficient in clock division"));
    };
    let mut r: Vec<_> = a.iter().map(|c| c.numer().clone()).collect();
    let limit = w.limits.max_coefficient_bits;
    while r.len() >= b.len() {
        let offset = r.len() - b.len();
        let Some(leading) = r.last() else {
            break;
        };
        w.charge()?;
        let shared = leading.gcd(divisor);
        let scale = divisor.abs() / &shared;
        let factor = if divisor.is_negative() {
            -leading / &shared
        } else {
            leading / &shared
        };
        // The highest coefficient cancels identically. No representative
        // larger than the caller's limit is ever retained between steps.
        r.pop();
        for (i, v) in r.iter_mut().enumerate() {
            w.charge()?;
            *v *= &scale;
            if v.bits() > limit {
                return Ok(None);
            }
            if i >= offset {
                w.charge()?;
                let t = b[i - offset].numer() * &factor;
                if t.bits() > limit {
                    return Ok(None);
                }
                w.charge()?;
                *v -= t;
                if v.bits() > limit {
                    return Ok(None);
                }
            }
        }
        while r.last().is_some_and(Zero::is_zero) {
            r.pop();
        }
    }
    reduce(r, w).map(Some)
}

/// Homogeneous Horner on (numerator, positive denominator). If the
/// unreduced powers could exceed the policy, use reduced rational Horner.
pub(super) fn sign(p: &[Q], x: &Q, w: &mut Work) -> Result<i8> {
    let bits = x.numer().bits().max(x.denom().bits());
    let bound = p
        .iter()
        .map(|c| c.numer().bits())
        .max()
        .unwrap_or(0)
        .saturating_add((bits + 1).saturating_mul(p.len() as u64));
    if bound > w.limits.max_coefficient_bits || !p.iter().all(Q::is_integer) {
        let y = evaluate(p, x, w)?;
        return Ok(if y.is_zero() {
            0
        } else if y.is_positive() {
            1
        } else {
            -1
        });
    }
    let Some((top, rest)) = p.split_last() else {
        return Ok(0);
    };
    let mut n = top.numer().clone();
    let mut d = BigInt::one();
    w.charge()?;
    for c in rest.iter().rev() {
        w.charge()?;
        n *= x.numer();
        w.charge()?;
        d *= x.denom();
        w.charge()?;
        n += c.numer() * &d;
    }
    Ok(if n.is_zero() {
        0
    } else if n.is_positive() {
        1
    } else {
        -1
    })
}
