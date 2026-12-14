//! Algebraic branches y = (H ± sqrt(D)) / A with A > 0. Existence and
//! contact multiplicity are decided by the original polynomials. The
//! stored spline must separately pass a whole-interval error proof.
use super::*;
use crate::analytic_ss::partition::{minus, plus};
mod fit;
mod pieces;

pub(super) struct Signs {
    discriminant: usize,
    slope: usize,
    h: usize,
    h_top: usize,
    bottom: usize,
    top: usize,
}

fn radical(h: Ordering, d: Ordering, boundary: Ordering, sign: Ordering) -> Ordering {
    // h² - D = A F(x,0), and (h-A)² - D = A F(x,1).
    if d.is_eq() || h == sign {
        return h;
    }
    if h.is_eq() {
        return sign;
    }
    if boundary.is_eq() {
        Ordering::Equal
    } else if boundary.is_gt() {
        h
    } else {
        sign
    }
}

impl Signs {
    pub fn new(chart: &mut Chart, eq: &equation::Equation, a: &Poly, d: usize) -> Self {
        Self {
            discriminant: d,
            slope: chart.add(equation::slope(&eq.discriminant)),
            h: chart.add(eq.center.clone()),
            h_top: chart.add(minus(&eq.center, a)),
            bottom: chart.add(eq.base.clone()),
            top: chart.add(minus(&plus(&eq.base, a), &plus(&eq.center, &eq.center))),
        }
    }
    pub(super) fn rim(&self, row: &[Ordering]) -> [bool; 2] {
        [row[self.bottom].is_eq(), row[self.top].is_eq()]
    }
    fn boundary(&self, row: &[Ordering], sign: Ordering) -> [Ordering; 2] {
        let d = row[self.discriminant];
        [
            radical(row[self.h], d, row[self.bottom], sign),
            radical(row[self.h_top], d, row[self.top], sign),
        ]
    }
    fn inside(&self, row: &[Ordering], sign: Ordering) -> bool {
        if row[self.discriminant].is_lt() {
            return false;
        }
        let [low, high] = self.boundary(row, sign);
        !low.is_lt() && !high.is_gt()
    }
    fn attached(&self, m: &Marks, i: usize, sign: Ordering) -> bool {
        (i > 0 && self.inside(&m.spans[i - 1], sign))
            || (i < m.spans.len() && self.inside(&m.spans[i], sign))
    }
    fn order(&self, row: &[Ordering]) -> usize {
        if !row[self.discriminant].is_eq() {
            0
        } else if row[self.slope].is_eq() {
            2
        } else {
            1
        }
    }
    pub fn resolve(&self, b: &mut Builder<'_>, m: &Marks) -> Option<()> {
        let eq = b.eq;
        let center = equation::bernstein(&eq.center, eq.degree);
        let signs = [Ordering::Less, Ordering::Greater];
        for (i, row) in m.vertices.iter().enumerate() {
            if row[self.discriminant].is_eq() {
                if self.inside(row, signs[0]) && signs.iter().all(|&s| !self.attached(m, i, s)) {
                    b.point(
                        m,
                        i,
                        &eq.center,
                        &center,
                        self.order(row) as u32,
                        self.rim(row).iter().position(|&hit| hit),
                    )?;
                }
                continue;
            }
            for sign in signs {
                if self.inside(row, sign) && !self.attached(m, i, sign) {
                    // A simple isolated contact can only lie on the retained
                    // square rim. Its solved coordinate is exactly 0 or 1.
                    let [low, high] = self.boundary(row, sign);
                    if low.is_eq() {
                        b.point(m, i, &[Q::zero()], &[Q::zero()], 1, Some(0))?;
                    } else if high.is_eq() {
                        let a = b.den_power.clone();
                        b.point(m, i, &a, &eq.den, 1, Some(1))?;
                    } else {
                        return None;
                    }
                }
            }
        }
        if m.spans.iter().all(|row| row[self.discriminant].is_lt()) {
            return Some(());
        }
        let bounds = fit::Bounds::new(eq, &center)?;
        let mut work = 0;
        for sign in signs {
            let mut chain = pieces::Chain::default();
            for (i, row) in m.spans.iter().enumerate() {
                if !self.inside(row, sign) {
                    continue;
                }
                let interval = fit::Interval {
                    lo: m.coordinates[i].clone(),
                    hi: m.coordinates[i + 1].clone(),
                    orders: [self.order(&m.vertices[i]), self.order(&m.vertices[i + 1])],
                    uncertainty: radius(m, i).max(radius(m, i + 1)),
                };
                chain.add(b, &bounds, interval, sign, 0, &mut work)?;
                if i + 1 == m.spans.len()
                    || !m.vertices[i + 1][self.discriminant].is_gt()
                    || !self.inside(&m.spans[i + 1], sign)
                {
                    chain.flush(b)?;
                }
            }
        }
        Some(())
    }
}
