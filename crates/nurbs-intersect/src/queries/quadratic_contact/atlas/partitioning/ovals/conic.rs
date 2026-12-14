//! A bounded conic in global UV coordinates. Normalize the quadratic
//! form to (p-c)^T M (p-c) - 1, keeping every coefficient rational.
//! No principal-axis extraction or floating comparison enters nesting.
use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Ellipse {
    pub center: [Q; 2],
    pub metric: [Q; 3],
}
fn det([a, b, c]: &[Q; 3]) -> Q {
    a * c - b * b
}
fn solve([a, b, c]: &[Q; 3], [d, e]: &[Q; 2]) -> Option<[Q; 2]> {
    let delta = det(&[a.clone(), b.clone(), c.clone()]);
    if !a.is_positive() || !delta.is_positive() {
        return None;
    }
    Some([(b * e - c * d) / &delta, (b * d - a * e) / delta])
}
impl Ellipse {
    pub fn extract(g: &Grid) -> Option<Self> {
        if g.size() != [3, 3]
            || !g.0[2][1].is_zero()
            || !g.0[1][2].is_zero()
            || !g.0[2][2].is_zero()
        {
            return None;
        }
        let p = &g.0;
        let sign = p[2][0].signum();
        let m = [
            &p[2][0] * &sign,
            &p[1][1] * &sign / int(2),
            &p[0][2] * &sign,
        ];
        let c = solve(&m, &[&p[1][0] * &sign / int(2), &p[0][1] * &sign / int(2)])?;
        let r = -g.eval(&c[0], &c[1]) * sign;
        r.is_positive().then(|| Self {
            center: c,
            metric: m.map(|v| v / &r),
        })
    }
    pub fn measure(&self) -> Q {
        det(&self.metric)
    }
    pub fn eval(&self, p: [&Q; 2]) -> Q {
        let [a, b, c] = &self.metric;
        let (u, v) = (p[0] - &self.center[0], p[1] - &self.center[1]);
        (a * &u + b * &v) * &u + (b * &u + c * &v) * &v - Q::one()
    }
    pub fn fits(&self, i: usize, range: &[Q; 2]) -> bool {
        let r2 = &self.metric[2 - 2 * i] / self.measure();
        let a = &self.center[i] - &range[0];
        let b = &range[1] - &self.center[i];
        a.is_positive() && b.is_positive() && &a * &a > r2 && &b * &b > r2
    }
    // The minimum on a rectangular box is at the centre, a stationary
    // point of a side, or a corner. This permits the same quadratic to
    // continue into neighbouring knot spans without a spurious refusal.
    pub fn outside(&self, r: &Rect) -> bool {
        if (0..2).all(|i| self.center[i] >= r[i][0] && self.center[i] <= r[i][1]) {
            return false;
        }
        for i in 0..2 {
            for x in &r[i] {
                let j = 1 - i;
                let y = &self.center[j]
                    - (&self.metric[1] * (x - &self.center[i])) / &self.metric[2 * j];
                let y = (&y).clamp(&r[j][0], &r[j][1]);
                if !self
                    .eval(if i == 0 { [x, y] } else { [y, x] })
                    .is_positive()
                {
                    return false;
                }
            }
        }
        true
    }
    fn linear(&self) -> [Q; 2] {
        let [x, y] = &self.center;
        let [a, b, c] = &self.metric;
        [-(a * x + b * y), -(b * x + c * y)]
    }

    // A positive minimum of t*f + (1-t)*g proves disjoint closed sets.
    // A positive minimum of t*f - (1-t)*g proves f inside g. Locate a
    // witness by the slope of this concave minimum. Only the exact
    // positive-definite form and its exact minimum authorize a result.
    pub fn certificate(&self, g: &Self, inside: bool, work: &mut Work) -> Option<bool> {
        let (u, v) = (self.linear(), g.linear());
        let (mut lo, mut hi) = (Q::zero(), Q::one());
        let sign = if inside { -Q::one() } else { Q::one() };
        for _ in 0..64 {
            work.charge(8)?;
            let t = (&lo + &hi) / int(2);
            let r = (Q::one() - &t) * &sign;
            let m = std::array::from_fn(|i| &self.metric[i] * &t + &g.metric[i] * &r);
            let d = std::array::from_fn(|i| &u[i] * &t + &v[i] * &r);
            let Some(x) = solve(&m, &d) else {
                lo = t;
                continue;
            };
            let a = self.eval(x.each_ref());
            let b = g.eval(x.each_ref()) * &sign;
            if (&a * &t + &b * (Q::one() - &t)).is_positive() {
                return Some(true);
            }
            if a > b {
                lo = t;
            } else if a < b {
                hi = t;
            } else {
                return Some(false);
            }
        }
        Some(false)
    }

    /// Prove that a complete adjacent graph lies strictly outside this
    /// oval. Neither endpoint samples nor a polygonal approximation suffice.
    pub fn clears(&self, axis: usize, g: &Branch, range: &[Q; 2], work: &mut Work) -> Option<()> {
        let x = product(&[-&self.center[1 - axis], Q::one()], &g.den);
        let y = minus(&g.num, &scale(&g.den, &self.center[axis]));
        let [u, v] = if axis == 1 { [x, y] } else { [y, x] };
        let [a, b, c] = &self.metric;
        let f = plus(&scale(&product(&u, &u), a), &scale(&product(&v, &v), c));
        let h = minus(
            &plus(&f, &scale(&product(&u, &v), &(b + b))),
            &product(&g.den, &g.den),
        );
        positive(&h, range, 0, work)
    }
}
fn positive(f: &Poly, range: &[Q; 2], depth: usize, work: &mut Work) -> Option<()> {
    work.charge(f.len() * f.len())?;
    let values = equation::bernstein(&polynomial::on_interval(f, range), f.len() - 1);
    if values.iter().all(Signed::is_positive) {
        return Some(());
    }
    if depth >= 32 || !values[0].is_positive() || !values.last()?.is_positive() {
        return None;
    }
    let x = (&range[0] + &range[1]) / int(2);
    positive(f, &[range[0].clone(), x.clone()], depth + 1, work)?;
    positive(f, &[x, range[1].clone()], depth + 1, work)
}
