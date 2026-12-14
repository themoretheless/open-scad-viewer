//! A quadratic branch over one strip has y = m(x) +/- sqrt(s(x)).
//! Keep branch existence, ordering and ties separate from the rounded
//! rational quadratic arc used to store it. The strip ends are exact.
use super::*;
use profiles::trim;
mod arc;
mod extension;
pub(super) use arc::lift;
pub(super) use extension::images;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Radical {
    pub square: Poly,
    pub negative: bool,
}

/// One real ordinate at a rational abscissa. Irrational values are isolated
/// between rational bounds. Equality uses canonical surds, not rounded y.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Height {
    pub center: Q,
    pub radicand: Q,
    pub negative: bool,
    pub lo: Q,
    pub hi: Q,
}

pub(super) fn sqrt(x: &Q) -> Option<(Q, Q)> {
    if x.is_negative() {
        return None;
    }
    if x.is_zero() {
        return Some((Q::zero(), Q::zero()));
    }
    if let Some(p) = equation::polynomial_sqrt(std::slice::from_ref(x)) {
        return Some((p[0].clone(), p[0].clone()));
    }
    let k = ((x.numer() << 224usize) / x.denom()).sqrt();
    let d = Q::one().numer() << 112usize;
    Some((Q::new(k.clone(), d.clone()), Q::new(k + 1, d)))
}

impl Height {
    pub fn fixed(y: Q) -> Self {
        Self {
            center: y.clone(),
            radicand: Q::zero(),
            negative: false,
            lo: y.clone(),
            hi: y,
        }
    }
    pub fn new(m: Q, s: Q, negative: bool) -> Option<Self> {
        let (lo, hi) = sqrt(&s)?;
        if lo == hi {
            return Some(Self::fixed(if negative { m - lo } else { m + lo }));
        }
        let (lo, hi) = if negative {
            (&m - hi, &m - lo)
        } else {
            (&m + lo, &m + hi)
        };
        Some(Self {
            center: m,
            radicand: s,
            negative,
            lo,
            hi,
        })
    }
    pub fn value(&self) -> Q {
        (&self.lo + &self.hi) / int(2)
    }
    pub fn cmp(&self, b: &Self) -> Option<Ordering> {
        if self == b {
            Some(Ordering::Equal)
        } else if self.hi < b.lo {
            Some(Ordering::Less)
        } else if self.lo > b.hi {
            Some(Ordering::Greater)
        } else {
            None
        }
    }
    // Horner in Q[z] / (z²-s). Keep the sign of z separate.
    pub(super) fn at(&self, g: &Grid, x: &Q, axis: usize) -> [Q; 2] {
        let (mut a, mut b) = (Q::zero(), Q::zero());
        for j in (0..g.size()[axis]).rev() {
            let coeff = if axis == 0 {
                value(&g.0[j], x)
            } else {
                g.0.iter().rev().fold(Q::zero(), |v, r| v * x + &r[j])
            };
            (a, b) = (
                &a * &self.center + &b * &self.radicand + coeff,
                &b * &self.center + a,
            );
        }
        if self.negative {
            b = -b;
        }
        if self.radicand.is_zero() {
            b = Q::zero();
        }
        [a, b]
    }
    pub fn ranks(
        &self,
        pieces: &[Vec<Piece>],
        cell: usize,
        k: usize,
        x: &Q,
        axis: usize,
    ) -> Vec<usize> {
        let values = pieces
            .iter()
            .map(|p| self.at(&p[cell].h[k], x, axis))
            .collect::<Vec<_>>();
        let compare = |i: usize, j: usize| {
            let [a, b] = std::array::from_fn(|d| &values[i][d] - &values[j][d]);
            let zero = Q::zero();
            if a.is_zero() || b.is_zero() || a.signum() == b.signum() {
                return (a + b).cmp(&zero);
            }
            let order = (&a * &a).cmp(&(&b * &b * &self.radicand));
            if a.is_negative() {
                order.reverse()
            } else {
                order
            }
        };
        let mut keys = (0..pieces.len()).collect::<Vec<_>>();
        keys.sort_by(|&a, &b| compare(a, b));
        let mut ranks = vec![0; keys.len()];
        for (i, group) in keys
            .chunk_by(|&a, &b| compare(a, b) == Ordering::Equal)
            .enumerate()
        {
            for &k in group {
                ranks[k] = i;
            }
        }
        ranks
    }
}

impl Radical {
    pub fn at(&self, x: &Q, m: Q) -> Option<Height> {
        Height::new(m, value(&self.square, x), self.negative)
    }
}
pub(super) fn branches(
    rows: &[Poly],
    cuts: &mut events::Cuts,
    work: &mut Work,
) -> Option<Vec<Branch>> {
    if rows[0].len() > 3 || rows[1].len() > 2 || rows[2].len() != 1 {
        return None;
    }
    let a = &rows[2][0];
    let num = trim(scale(&rows[1], &(-Q::one() / (int(2) * a))));
    let square = trim(minus(&product(&num, &num), &scale(&rows[0], &a.recip())));
    cuts.add(square.clone(), work)?;
    // Break an elliptic semicircle at its crown to keep every weight positive.
    if square.len() == 3 && square[2].is_negative() {
        cuts.add(vec![square[1].clone(), &square[2] * int(2)], work)?;
    }
    Some(
        [false, true]
            .map(|negative| Branch {
                num: num.clone(),
                den: vec![Q::one()],
                radical: Some(Radical {
                    square: square.clone(),
                    negative,
                }),
            })
            .to_vec(),
    )
}

// Multiplication by the conjugates supplies all possible equalities.
// Extra real roots merely subdivide the common strips.
pub(super) fn equation(a: &Branch, b: &Branch, delta: Poly) -> Poly {
    let square = |p: &Poly| product(p, p);
    match (&a.radical, &b.radical) {
        (None, None) => delta,
        (Some(r), None) => minus(&square(&delta), &product(&r.square, &square(&b.den))),
        (None, Some(r)) => minus(&square(&delta), &product(&r.square, &square(&a.den))),
        (Some(r), Some(s)) => {
            let d = minus(&minus(&square(&delta), &r.square), &s.square);
            minus(&square(&d), &scale(&product(&r.square, &s.square), &int(4)))
        }
    }
}
