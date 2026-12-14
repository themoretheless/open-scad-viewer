//! Exact bivariate polynomials in the *global* normalized U and V clocks.
//! Knot insertion and subdivision must not introduce a new contact through
//! rounding. Keep all four homogeneous coordinates in Q until storage.
use super::*;
use crate::analytic_ss::partition::{plus, product, scale};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Grid(pub Vec<Poly>);

fn transpose(rows: &[Poly]) -> Vec<Poly> {
    (0..rows[0].len())
        .map(|i| rows.iter().map(|r| r[i].clone()).collect())
        .collect()
}

// Horner substitution x = start + (stop-start) t.
pub(super) fn on_interval(p: &[Q], ends: &[Q; 2]) -> Poly {
    if ends[0].is_zero() && ends[1].is_one() {
        return p.to_vec();
    }
    let slope = &ends[1] - &ends[0];
    let mut out = vec![Q::zero(); p.len()];
    for (n, x) in p.iter().rev().enumerate() {
        for i in (1..=n).rev() {
            out[i] = &ends[0] * &out[i] + &slope * &out[i - 1];
        }
        out[0] = x + &ends[0] * &out[0];
    }
    out
}

impl Grid {
    pub fn zero(p: usize, q: usize) -> Self {
        Self(vec![vec![Q::zero(); q + 1]; p + 1])
    }
    pub fn compact(mut self) -> Self {
        while self.0.len() > 1 && self.0.last().is_some_and(|r| r.iter().all(Zero::is_zero)) {
            self.0.pop();
        }
        let n = self
            .0
            .iter()
            .filter_map(|r| r.iter().rposition(|x| !x.is_zero()))
            .max()
            .unwrap_or(0)
            + 1;
        for row in &mut self.0 {
            row.truncate(n);
        }
        self
    }
    pub fn first(&self) -> Option<(usize, usize, &Q)> {
        self.0.iter().enumerate().find_map(|(i, r)| {
            r.iter()
                .enumerate()
                .find(|(_, v)| !v.is_zero())
                .map(|(j, x)| (i, j, x))
        })
    }
    pub fn size(&self) -> [usize; 2] {
        [self.0.len(), self.0[0].len()]
    }
    pub fn add_scaled(&mut self, other: &Self, scale: &Q) {
        if scale.is_zero() {
            return;
        }
        let n = self.0[0].len().max(other.0[0].len());
        if n > self.0[0].len() {
            for r in &mut self.0 {
                r.resize(n, Q::zero());
            }
        }
        self.0
            .resize_with(self.0.len().max(other.0.len()), || vec![Q::zero(); n]);
        for (r, t) in self.0.iter_mut().zip(&other.0) {
            for (z, x) in r.iter_mut().zip(t) {
                if !x.is_zero() {
                    *z += x * scale;
                }
            }
        }
    }
    pub fn scaled(&self, f: &Q) -> Self {
        Self(self.0.iter().map(|r| scale(r, f)).collect()).compact()
    }
    pub fn minus(mut self, b: &Self) -> Self {
        self.add_scaled(b, &(-Q::one()));
        self.compact()
    }
    pub fn mul(&self, b: &Self) -> Self {
        let [n, m] = self.size();
        let [r, s] = b.size();
        let mut result = Self::zero(n + r - 2, m + s - 2);
        for (i, row) in self.0.iter().enumerate() {
            for (j, x) in row.iter().enumerate() {
                if x.is_zero() {
                    continue;
                }
                for (k, a) in b.0.iter().enumerate() {
                    for (l, y) in a.iter().enumerate() {
                        if !y.is_zero() {
                            result.0[i + k][j + l] += x * y;
                        }
                    }
                }
            }
        }
        result.compact()
    }
    pub fn derivative(&self, axis: usize) -> Self {
        let [n, m] = self.size();
        let mut g = Self::zero(n - 1, m - 1);
        for (i, row) in self.0.iter().enumerate() {
            for (j, x) in row.iter().enumerate() {
                let mut ij = [i, j];
                let k = ij[axis];
                if k > 0 {
                    ij[axis] -= 1;
                    g.0[ij[0]][ij[1]] = x * int(k);
                }
            }
        }
        g.compact()
    }
    pub fn ratio(&self, den: &Self) -> Option<Q> {
        let (i, j, d) = den.first()?;
        let r = self.0.get(i)?.get(j)? / d;
        (!r.is_zero() && *self == den.scaled(&r)).then_some(r)
    }
    pub fn map(&self, m: UvEquivalence) -> Self {
        let mut g = if m.transpose {
            transpose(&self.0)
        } else {
            self.0.clone()
        };
        let reverse = |r: &Poly| on_interval(r, &[Q::one(), Q::zero()]);
        if m.reverse_u {
            g = transpose(&transpose(&g).iter().map(reverse).collect::<Vec<_>>());
        }
        if m.reverse_v {
            g = g.iter().map(reverse).collect();
        }
        Self(g)
    }
    pub fn controls(&self, rect: &Rect, degree: [usize; 2]) -> Vec<Poly> {
        let convert = |r: &Poly, k| equation::bernstein(&on_interval(r, &rect[k]), degree[k]);
        let v: Vec<_> = self.0.iter().map(|r| convert(r, 1)).collect();
        transpose(
            &transpose(&v)
                .iter()
                .map(|r| convert(r, 0))
                .collect::<Vec<_>>(),
        )
    }
    pub fn eval(&self, u: &Q, v: &Q) -> Q {
        self.0
            .iter()
            .rev()
            .fold(Q::zero(), |a, r| a * u + value(r, v))
    }
}

struct Window {
    start: usize,
    range: [Q; 2],
    polys: Vec<Poly>,
}

// Only the order-zero basis of the selected nonempty span is active.
// O(p³) coefficient operations, independent of the number of other spans.
fn windows(knots: &[f64], p: usize) -> Option<Vec<Window>> {
    let n = knots.len() - 1 - p;
    let origin = q(knots[p])?;
    let length = q(knots[n])? - &origin;
    let k = knots
        .iter()
        .map(|&x| Some((q(x)? - &origin) / &length))
        .collect::<Option<Vec<_>>>()?;
    let mut out = Vec::new();
    for s in p..n {
        if k[s] == k[s + 1] {
            continue;
        }
        let mut current = vec![vec![Q::one()]];
        for d in 1..=p {
            let mut next = vec![vec![]; d + 1];
            for (j, row) in current.iter().enumerate() {
                let i = s + 1 - d + j;
                let inv = (&k[i + d] - &k[i]).recip();
                let left = product(row, &[&k[i + d] * &inv, -&inv]);
                let right = product(row, &[-&k[i] * &inv, inv]);
                next[j] = plus(&next[j], &left);
                next[j + 1] = right;
            }
            current = next;
        }
        out.push(Window {
            start: s - p,
            range: [k[s].clone(), k[s + 1].clone()],
            polys: current,
        });
    }
    Some(out)
}

pub(super) fn pieces(s: &Surface) -> Option<Vec<Piece>> {
    let u = windows(&s.knots_u, s.degree_u)?;
    let v = windows(&s.knots_v, s.degree_v)?;
    let mut out = Vec::with_capacity(u.len() * v.len());
    for a in &u {
        for b in &v {
            let mut h: [Grid; 4] = std::array::from_fn(|_| Grid::zero(s.degree_u, s.degree_v));
            for (i, r) in a.polys.iter().enumerate() {
                for (j, c) in b.polys.iter().enumerate() {
                    let (x, y) = (a.start + i, b.start + j);
                    let point = &s.control_points[x][y];
                    let w = q(s.weights[x][y])?;
                    let hh = [q(point[0])? * &w, q(point[1])? * &w, q(point[2])? * &w, w];
                    for (k, ru) in r.iter().enumerate() {
                        if ru.is_zero() {
                            continue;
                        }
                        for (l, cv) in c.iter().enumerate() {
                            if cv.is_zero() {
                                continue;
                            }
                            let basis = ru * cv;
                            for (g, z) in h.iter_mut().zip(&hh) {
                                g.0[k][l] += &basis * z;
                            }
                        }
                    }
                }
            }
            let h = h.map(Grid::compact);
            if h.iter()
                .flat_map(|g| g.0.iter().flatten())
                .any(|x| x.numer().bits().max(x.denom().bits()) > 4096)
            {
                return None;
            }
            out.push(Piece {
                rect: [a.range.clone(), b.range.clone()],
                h,
            });
        }
    }
    Some(out)
}

impl Grid {
    /// Remove all factors (parameter-cut) along an entire panel edge.
    /// Zero remainders are required over Q on every transverse coefficient.
    pub fn take_line(&mut self, axis: usize, cut: &Q) -> u32 {
        let mut rows = if axis == 0 {
            transpose(&self.0)
        } else {
            self.0.clone()
        };
        let mut order = 0;
        while rows[0].len() > 1 {
            let mut quotients = Vec::with_capacity(rows.len());
            for row in &rows {
                let mut q = row[1..].to_vec();
                for i in (1..q.len()).rev() {
                    q[i - 1] = &q[i - 1] + cut * &q[i];
                }
                if !(&row[0] + cut * &q[0]).is_zero() {
                    break;
                }
                quotients.push(q);
            }
            if quotients.len() != rows.len() {
                break;
            }
            rows = quotients;
            order += 1;
        }
        if order > 0 {
            self.0 = if axis == 0 { transpose(&rows) } else { rows };
        }
        order
    }
}
