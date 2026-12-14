//! Exact projection comparisons on homogeneously scaled integer points.
//! All scales are positive. The sign of each dot product difference is
//! therefore identical to that on normalized rational control points.
use super::P;
use num_bigint::BigInt;
use std::cmp::Ordering;

pub(super) type Direction = [BigInt; 3];
pub(super) struct Point {
    x: Direction,
    w: BigInt,
}

impl Point {
    pub(super) fn new(p: &P) -> Self {
        let d = p.each_ref().map(|x| x.denom());
        if d[0] == d[1] && d[1] == d[2] {
            return Self {
                x: p.each_ref().map(|x| x.numer().clone()),
                w: d[0].clone(),
            };
        }
        Self {
            x: std::array::from_fn(|i| p[i].numer() * d[(i + 1) % 3] * d[(i + 2) % 3]),
            w: d[0] * d[1] * d[2],
        }
    }
    pub(super) fn sub(&self, p: &Self) -> Direction {
        if self.w == p.w {
            return std::array::from_fn(|i| &self.x[i] - &p.x[i]);
        }
        std::array::from_fn(|i| &self.x[i] * &p.w - &p.x[i] * &self.w)
    }
    fn project(&self, n: &Direction) -> BigInt {
        &self.x[0] * &n[0] + &self.x[1] * &n[1] + &self.x[2] * &n[2]
    }
}

pub(super) fn cross(a: &Direction, b: &Direction) -> Direction {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}

fn compare(x: &BigInt, w: &BigInt, y: &BigInt, v: &BigInt) -> Ordering {
    if w == v {
        x.cmp(y)
    } else {
        (x * v).cmp(&(y * w))
    }
}

/// The first two projections fix the only possible strict ordering.
/// Stop immediately on a single counterexample, including an exact tie.
pub(super) fn separates(a: &[Point], b: &[Point], n: &Direction) -> bool {
    let x = a[0].project(n);
    let y = b[0].project(n);
    let (lower, upper, mut max, limit) = match compare(&x, &a[0].w, &y, &b[0].w) {
        Ordering::Equal => return false,
        Ordering::Less => (a, b, x, y),
        Ordering::Greater => (b, a, y, x),
    };
    let mut weight = &lower[0].w;
    for p in &lower[1..] {
        let v = p.project(n);
        if compare(&v, &p.w, &max, weight) != Ordering::Greater {
            continue;
        }
        if compare(&v, &p.w, &limit, &upper[0].w) != Ordering::Less {
            return false;
        }
        max = v;
        weight = &p.w;
    }
    upper[1..]
        .iter()
        .all(|p| compare(&p.project(n), &p.w, &max, weight) == Ordering::Greater)
}
