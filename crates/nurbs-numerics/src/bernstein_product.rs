//! Products of Bernstein polynomials held as outward intervals, with exact binomials
//! where binary64 can represent them.
use crate::{Result, check, distance_bounds::Interval};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
type Factors = BTreeMap<(usize, usize), Rc<[Interval]>>;
pub fn choose(n: usize, k: usize) -> f64 {
    // n <= 50: all integer intermediates and results fit u64, and the result
    // is below 2^53, hence exactly representable as binary64.
    let mut v = 1u64;
    for i in 0..k.min(n - k) {
        v = v * (n - i) as u64 / (i + 1) as u64;
    }
    v as f64
}
pub fn binomials(n: usize) -> Result<Vec<Interval>> {
    if n <= 48 {
        return Ok((0..=n).map(|k| Interval::point(choose(n, k))).collect());
    }
    // Above the exactly representable integer range, retain each division
    // and product as an outward interval. Never round a large binomial into
    // an allegedly exact authored scalar, or overflow the old u64 recurrence.
    let mut out = vec![Interval::point(1.); n + 1];
    for k in 1..=n / 2 {
        out[k] = out[k - 1]
            .mul(Interval::point((n - k + 1) as f64))?
            .div(Interval::point(k as f64))?;
        out[n - k] = out[k];
    }
    Ok(out)
}
/// Degree pairs up to this one keep their factors between products.
const KEPT_DEGREE: usize = 24;

/// `C(p, i) C(q, j) / C(p + q, i + j)` in rows of `j`.
fn factors(p: usize, q: usize) -> Result<Rc<[Interval]>> {
    thread_local! {
        static KEPT: RefCell<Factors> = const { RefCell::new(BTreeMap::new()) };
    }
    if let Some(known) = KEPT.with_borrow(|kept| kept.get(&(p, q)).cloned()) {
        return Ok(known);
    }
    let (ca, cb, cc) = (binomials(p)?, binomials(q)?, binomials(p + q)?);
    let mut out = Vec::with_capacity((p + 1) * (q + 1));
    for (i, &x) in ca.iter().enumerate() {
        for (j, &y) in cb.iter().enumerate() {
            out.push(x.mul(y)?.div(cc[i + j])?);
        }
    }
    let out: Rc<[Interval]> = out.into();
    if p.max(q) <= KEPT_DEGREE {
        KEPT.with_borrow_mut(|kept| kept.insert((p, q), out.clone()));
    }
    Ok(out)
}
pub fn mul(a: &[Interval], b: &[Interval]) -> Result<Vec<Interval>> {
    let (p, q) = (a.len() - 1, b.len() - 1);
    // Position composition keeps degree <=160; graph jet residuals need <=256.
    check(
        p + q <= 256,
        "Correlated composition polynomial work exceeds degree 256",
    )?;
    let factors = factors(p, q)?;
    let mut out = vec![Interval::point(0.); p + q + 1];
    for ((i, &x), row) in a.iter().enumerate().zip(factors.chunks_exact(q + 1)) {
        for ((j, &y), &factor) in b.iter().enumerate().zip(row) {
            out[i + j] = out[i + j].add(x.mul(y)?.mul(factor)?)?;
        }
    }
    Ok(out)
}
