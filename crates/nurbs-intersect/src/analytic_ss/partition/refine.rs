//! Evaluate the exact sign at an arrangement sample without rational normalization.
use super::*;

pub(super) fn at(p: &[Q], x: &Q) -> Ordering {
    let Some((top, rest)) = p.split_last() else {
        return Equal;
    };
    // Horner with a positive implicit denominator. Avoid reducing the
    // intermediate rationals on every operation in the bisection loop.
    let mut n = top.numer().clone();
    let mut d = top.denom().clone();
    for c in rest.iter().rev() {
        d *= x.denom();
        n *= x.numer();
        n *= c.denom();
        n += c.numer() * &d;
        d *= c.denom();
    }
    n.cmp(&Default::default())
}
