//! Signed polynomials on the first cone's direction circle. The coordinate
//! y has two sheets and y²=W(t). Reduction into p(t)+y q(t) is exact.
//! A candidate root only changes the answer after the signs of the two
//! summands have been checked. Squaring alone would admit the other sheet.
use super::*;

#[derive(Clone)]
pub(super) struct Ring {
    pub p: Poly,
    pub q: Poly,
}
impl Ring {
    pub fn base(p: Poly) -> Self {
        Self {
            p,
            q: vec![Q::zero()],
        }
    }
    pub fn constant(c: Q) -> Self {
        Self::base(vec![c])
    }
    pub fn sub(&self, b: &Self) -> Self {
        Self {
            p: minus(&self.p, &b.p),
            q: minus(&self.q, &b.q),
        }
    }
    pub fn mul(&self, b: &Self, w: &Poly) -> Self {
        Self {
            p: plus(
                &product(&self.p, &b.p),
                &product(&product(&self.q, &b.q), w),
            ),
            q: plus(&product(&self.p, &b.q), &product(&self.q, &b.p)),
        }
    }
    pub fn scale(&self, c: &Q) -> Self {
        Self {
            p: scale(&self.p, c),
            q: scale(&self.q, c),
        }
    }
    pub fn derivative(&self, w: &Poly) -> Self {
        let diff = |p: &Poly| -> Poly {
            let mut d: Poly = p
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, x)| x * Q::from_integer(i.into()))
                .collect();
            if d.is_empty() {
                d.push(Q::zero());
            }
            d
        };
        // Tangential derivation 2y d/dt includes the two points y=0.
        Self {
            p: plus(
                &scale(&product(w, &diff(&self.q)), &Q::from_integer(2.into())),
                &product(&diff(w), &self.q),
            ),
            q: scale(&diff(&self.p), &Q::from_integer(2.into())),
        }
    }
    pub fn register(&self, chart: &mut Chart, w: &Poly) -> Predicate {
        let p = chart.add(self.p.clone());
        if self.q.iter().all(Zero::is_zero) {
            return Predicate { p, q: None };
        }
        let b = chart.add(self.q.clone());
        let d = chart.add(minus(&square(&self.p), &product(w, &square(&self.q))));
        Predicate { p, q: Some((b, d)) }
    }
    pub fn render(&self, t: &Q, y: i8, w: &Q) -> Result<f64> {
        let b = value(&self.q, t);
        render(&value(&self.p, t), &if y < 0 { -b } else { b }, w)
    }
}
#[derive(Clone, Copy)]
pub(super) struct Predicate {
    p: usize,
    q: Option<(usize, usize)>,
}
pub(super) struct Location<'a> {
    pub row: &'a [Ordering],
    pub y: Ordering,
}
pub(super) fn times(a: Ordering, b: Ordering) -> Ordering {
    match a {
        Less => b.reverse(),
        Equal => Equal,
        Greater => b,
    }
}
impl Predicate {
    pub fn sign(self, x: &Location<'_>) -> Ordering {
        let a = x.row[self.p];
        let Some((b, d)) = self.q else {
            return a;
        };
        combine(a, times(x.y, x.row[b]), || x.row[d])
    }
}

pub(super) struct Equation {
    pub a: Ring,
    pub b: Ring,
    pub c: Q,
    pub delta: Ring,
}
#[derive(Clone, Copy)]
pub(super) struct Signs {
    pub a: Ordering,
    pub b: Ordering,
    pub delta: Ordering,
}
pub(super) struct Quadratic {
    pub a: Predicate,
    pub b: Predicate,
    pub delta: Predicate,
    pub derivative: Predicate,
}
impl Equation {
    pub fn register(&self, chart: &mut Chart, w: &Poly) -> Quadratic {
        Quadratic {
            a: self.a.register(chart, w),
            b: self.b.register(chart, w),
            delta: self.delta.register(chart, w),
            derivative: self.delta.derivative(w).register(chart, w),
        }
    }
    /// Sign of A s² + B s + C at s=(-b+branch*sqrt(delta))/(2a).
    /// v=aB-Ab, e=aC-Ac, and u=2ae-bv reduce it to
    /// (u + branch*v*sqrt(delta))/(2a²). The sign of the squared
    /// difference is that of e²-v(bC-cB), cancelling the factor 4a².
    pub fn test(&self, chart: &mut Chart, w: &Poly, [aa, bb, cc]: [Ring; 3]) -> Constraint {
        let v = self.a.mul(&bb, w).sub(&aa.mul(&self.b, w));
        let e = self.a.mul(&cc, w).sub(&aa.scale(&self.c));
        let u = self
            .a
            .mul(&e, w)
            .scale(&Q::from_integer(2.into()))
            .sub(&self.b.mul(&v, w));
        let z = self.b.mul(&cc, w).sub(&bb.scale(&self.c));
        let result = e.mul(&e, w).sub(&v.mul(&z, w));
        let linear = aa
            .scale(&sq(&self.c))
            .sub(&bb.mul(&self.b, w).scale(&self.c))
            .sub(
                &cc.mul(&self.b.mul(&self.b, w), w)
                    .scale(&Q::from_integer((-1).into())),
            );
        Constraint {
            u: u.register(chart, w),
            v: v.register(chart, w),
            result: result.register(chart, w),
            linear: linear.register(chart, w),
        }
    }
}
impl Quadratic {
    pub fn signs(&self, x: &Location<'_>) -> Signs {
        Signs {
            a: self.a.sign(x),
            b: self.b.sign(x),
            delta: self.delta.sign(x),
        }
    }
}

pub(super) struct Constraint {
    u: Predicate,
    v: Predicate,
    result: Predicate,
    linear: Predicate,
}
impl Constraint {
    pub fn at(&self, x: &Location<'_>, s: Signs, branch: Ordering) -> Ordering {
        if s.a == Equal {
            return self.linear.sign(x);
        }
        let v = if s.delta == Equal {
            Equal
        } else {
            times(branch, self.v.sign(x))
        };
        combine(self.u.sign(x), v, || self.result.sign(x))
    }
}
