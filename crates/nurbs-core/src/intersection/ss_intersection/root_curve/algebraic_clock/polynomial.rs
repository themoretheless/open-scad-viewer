use super::*;
mod integer;
pub(super) struct Work {
    pub used: usize,
    limits: SsAlgebraicClockLimits,
}
impl Work {
    pub fn new(limits: SsAlgebraicClockLimits) -> Result<Self> {
        check(
            (1..=64).contains(&limits.max_degree)
                && (1..=1000000).contains(&limits.max_operations)
                && (64..=131072).contains(&limits.max_coefficient_bits),
            "Invalid exact clock work policy",
        )?;
        Ok(Self { used: 0, limits })
    }
    pub fn input(&mut self, value: Q) -> Result<Q> {
        let value = self.keep(value)?;
        let canonical = Q::new(value.numer().clone(), value.denom().clone());
        check(
            value.numer() == canonical.numer() && value.denom() == canonical.denom(),
            "Exact clock inputs require canonical rational coefficients and bounds",
        )?;
        Ok(value)
    }
    fn charge(&mut self) -> Result<()> {
        if self.used == self.limits.max_operations {
            return Err(crate::resource("Exact clock operation work exhausted"));
        }
        self.used += 1;
        Ok(())
    }
    pub fn keep(&mut self, value: Q) -> Result<Q> {
        self.charge()?;
        check(
            value.denom().is_positive(),
            "Invalid exact clock rational denominator",
        )?;
        if value.numer().bits() > self.limits.max_coefficient_bits
            || value.denom().bits() > self.limits.max_coefficient_bits
        {
            return Err(crate::resource("Exact clock coefficient size exhausted"));
        }
        Ok(value)
    }
}
pub(super) fn trim(p: &mut Vec<Q>) {
    while p.last().is_some_and(|x| x.is_zero()) {
        p.pop();
    }
}
pub(super) fn evaluate(p: &[Q], x: &Q, w: &mut Work) -> Result<Q> {
    let mut value = Q::zero();
    for c in p.iter().rev() {
        let a = w.keep(value * x)?;
        value = w.keep(a + c)?;
    }
    Ok(value)
}
fn derivative(p: &[Q], w: &mut Work) -> Result<Vec<Q>> {
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(i, c)| w.keep(c * Q::from_integer(i.into())))
        .collect()
}
fn remainder(a: &[Q], b: &[Q], w: &mut Work) -> Result<Vec<Q>> {
    check(!b.is_empty(), "Exact clock division by zero")?;
    if let Some(r) = integer::remainder(a, b, w)? {
        return Ok(r);
    }
    let mut r = a.to_vec();
    while !r.is_empty() && r.len() >= b.len() {
        let offset = r.len() - b.len();
        let f = w.keep(r.last().unwrap() / b.last().unwrap())?;
        for (i, c) in b.iter().enumerate() {
            let t = w.keep(&f * c)?;
            r[offset + i] = w.keep(&r[offset + i] - t)?;
        }
        trim(&mut r);
    }
    Ok(r)
}
pub(super) fn sturm(p: &[Q], w: &mut Work) -> Result<Vec<Vec<Q>>> {
    let first = integer::primitive(p, w)?;
    let second = derivative(&first, w)?;
    let mut chain = vec![first, second];
    loop {
        let n = chain.len();
        let r = remainder(&chain[n - 2], &chain[n - 1], w)?;
        if r.is_empty() {
            break;
        }
        let negative = r
            .into_iter()
            .map(|c| w.keep(-c))
            .collect::<Result<Vec<_>>>()?;
        chain.push(negative);
        check(
            chain.len() <= p.len() + 1,
            "Exact clock Sturm chain degree did not decrease",
        )?;
    }
    Ok(chain)
}
fn variations(chain: &[Vec<Q>], x: &Q, w: &mut Work) -> Result<usize> {
    let mut last = 0;
    let mut changes = 0;
    for p in chain {
        let sign = integer::sign(p, x, w)?;
        if sign != 0 {
            if last != 0 && last != sign {
                changes += 1;
            }
            last = sign;
        }
    }
    Ok(changes)
}
pub(super) fn count(chain: &[Vec<Q>], d: &[Q; 2], w: &mut Work) -> Result<usize> {
    let a = variations(chain, &d[0], w)?;
    let b = variations(chain, &d[1], w)?;
    a.checked_sub(b)
        .ok_or_else(|| crate::input("Exact clock Sturm variations inconsistent"))
}

pub(super) fn gcd(a: &[Q], b: &[Q], w: &mut Work) -> Result<Vec<Q>> {
    let (mut a, mut b) = (integer::primitive(a, w)?, integer::primitive(b, w)?);
    while !b.is_empty() {
        let r = remainder(&a, &b, w)?;
        a = b;
        b = r;
    }
    Ok(a)
}

/// The Sturm variations on both sides of one rational cut. They are
/// computed together. Two child intervals share the exact same cut.
#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub root: bool,
    before: usize,
    after: usize,
}

impl Cut {
    pub(super) fn at(chain: &[Vec<Q>], x: &Q, w: &mut Work) -> Result<Self> {
        let mut last = [0; 2];
        let mut changes = [0; 2];
        let mut root = false;
        for (index, p) in chain.iter().enumerate() {
            let mut sign = integer::sign(p, x, w)?;
            let mut odd = false;
            if sign == 0 {
                root |= index == 0;
                let mut current = derivative(p, w)?;
                while !current.is_empty() {
                    odd = !odd;
                    sign = integer::sign(&current, x, w)?;
                    if sign != 0 {
                        break;
                    }
                    current = derivative(&current, w)?;
                }
                check(sign != 0, "Zero polynomial in the Sturm sequence")?;
            }
            // The first nonzero Taylor term flips on the left exactly at
            // an odd-order zero. This includes repeated endpoints.
            for (k, v) in [if odd { -sign } else { sign }, sign]
                .into_iter()
                .enumerate()
            {
                if last[k] != 0 && last[k] != v {
                    changes[k] += 1;
                }
                last[k] = v;
            }
        }
        Ok(Self {
            root,
            before: changes[0],
            after: changes[1],
        })
    }

    pub(super) fn until(self, end: Self) -> Result<usize> {
        self.after
            .checked_sub(end.before)
            .ok_or_else(|| crate::input("Open clock root count is inconsistent"))
    }
}

/// The final nonzero member of the signed remainder sequence is gcd(p,p')
/// up to a nonzero scalar. Division gives one sign change per distinct
/// root, even for an even-order contact. The root isolator is unchanged.
fn square_free(chain: &[Vec<Q>], w: &mut Work) -> Result<Vec<Q>> {
    let divisor = chain
        .last()
        .ok_or_else(|| crate::input("Missing clock Sturm sequence"))?;
    let leading = divisor
        .last()
        .filter(|c| !c.is_zero())
        .ok_or_else(|| crate::input("Invalid final Sturm member"))?;
    let mut r = chain[0].clone();
    check(divisor.len() <= r.len(), "Invalid clock divisor degree")?;
    let mut quotient = vec![Q::zero(); r.len() + 1 - divisor.len()];
    while r.len() >= divisor.len() {
        let shift = r.len() - divisor.len();
        let f = w.keep(&r[r.len() - 1] / leading)?;
        for (i, c) in divisor.iter().enumerate() {
            let term = w.keep(c * &f)?;
            r[i + shift] = w.keep(&r[i + shift] - term)?;
        }
        quotient[shift] = f;
        trim(&mut r);
    }
    check(
        r.is_empty(),
        "The final Sturm member must divide its source",
    )?;
    integer::primitive(&quotient, w)
}

pub(super) fn refine(
    chain: &[Vec<Q>],
    d: &mut [Q; 2],
    bisections: usize,
    w: &mut Work,
) -> Result<()> {
    if bisections == 0 || d[0] == d[1] {
        return Ok(());
    }
    let Some(mut p) = chain.first() else {
        return Err(crate::input("Missing selected-root proof"));
    };
    if d[0].is_negative() && d[1].is_positive() && p[0].is_zero() {
        *d = [Q::zero(), Q::zero()];
        return Ok(());
    }
    let simple;
    let mut left = integer::sign(p, &d[0], w)?;
    let mut right = integer::sign(p, &d[1], w)?;
    if left == right {
        simple = square_free(chain, w)?;
        p = &simple;
        left = integer::sign(p, &d[0], w)?;
        right = integer::sign(p, &d[1], w)?;
    }
    check(
        left != 0 && left == -right,
        "Clock refinement contradicts unique-root ownership",
    )?;
    for _ in 0..bisections {
        let sum = w.keep(&d[0] + &d[1])?;
        let mid = w.keep(sum / Q::from_integer(2.into()))?;
        let sign = integer::sign(p, &mid, w)?;
        if sign == 0 {
            *d = [mid.clone(), mid];
            break;
        }
        d[usize::from(sign != left)] = mid;
    }
    Ok(())
}
