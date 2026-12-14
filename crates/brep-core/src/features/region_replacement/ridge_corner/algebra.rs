//! Exact, low-degree polynomial algebra. A common denominator per field
//! avoids reducing a rational after every multiply-add in the blossom.
use super::*;
type I = BigInt;

#[derive(Clone)]
pub(super) struct Poly {
    p: BTreeMap<(usize, usize), I>,
    den: I,
}

fn choose(n: usize, k: usize) -> i64 {
    if k > n {
        return 0;
    }
    (1..=k.min(n - k)).fold(1, |r, j| r * (n + 1 - j) as i64 / j as i64)
}
fn factorial(n: usize) -> i64 {
    (1..=n as i64).product()
}

impl Poly {
    pub fn constant(q: &Q) -> Self {
        Self {
            p: BTreeMap::from([((0, 0), q.numer().clone())]),
            den: q.denom().clone(),
        }
    }
    pub fn linear(axis: &Point) -> Self {
        let [a, b] = axis;
        Self {
            p: BTreeMap::from([
                ((1, 0), a.numer() * b.denom()),
                ((0, 1), b.numer() * a.denom()),
            ]),
            den: a.denom() * b.denom(),
        }
        .clean()
    }
    fn clean(mut self) -> Self {
        self.p.retain(|_, v| !v.is_zero());
        self
    }
    pub fn degree(&self) -> usize {
        self.p.keys().map(|(i, j)| i + j).max().unwrap_or(0)
    }
    pub fn scale(mut self, q: &Q) -> Self {
        for x in self.p.values_mut() {
            *x *= q.numer()
        }
        self.den *= q.denom();
        self.clean()
    }
    pub fn plus(mut self, b: &Self) -> Self {
        if b.p.is_empty() {
            return self;
        }
        if self.p.is_empty() {
            return b.clone();
        }
        let ratio = Q::new(self.den.clone(), b.den.clone());
        if !ratio.denom().is_one() {
            self.den *= ratio.denom();
            for x in self.p.values_mut() {
                *x *= ratio.denom()
            }
        }
        for (&ij, v) in &b.p {
            *self.p.entry(ij).or_default() += v * ratio.numer()
        }
        self.clean()
    }
    pub fn sub(self, b: &Self) -> Self {
        self.plus(&b.clone().scale(&int(-1)))
    }
    pub fn times(&self, b: &Self) -> Self {
        let mut p = BTreeMap::<_, I>::new();
        for (&(i, j), a) in &self.p {
            for (&(h, k), c) in &b.p {
                *p.entry((i + h, j + k)).or_default() += a * c
            }
        }
        Self {
            p,
            den: &self.den * &b.den,
        }
        .clean()
    }
    pub fn series(&self, terms: &[i64]) -> Self {
        terms.iter().rev().fold(Self::constant(&int(0)), |p, &v| {
            p.times(self).plus(&Self::constant(&int(v)))
        })
    }
    pub fn derivative(&self, k: usize) -> Self {
        let p = self
            .p
            .iter()
            .filter_map(|(&(i, j), v)| {
                let mut ij = [i, j];
                let n = ij[k];
                ij[k] = n.checked_sub(1)?;
                Some(((ij[0], ij[1]), v * n))
            })
            .collect();
        Self {
            p,
            den: self.den.clone(),
        }
    }
    pub fn value(&self, point: &Point) -> Q {
        let b = Basis::new(point, point, self.degree());
        let value = self.p.iter().fold(I::zero(), |s, (&(i, j), v)| {
            s + v * &b.x[i][0] * &b.y[j][0] * &b.pad[i + j]
        });
        Q::new(value, &self.den * b.den)
    }
    /// Polynomial restricted to the straight segment a..b. A second
    /// accumulator integrates each homogeneous term by the divergence
    /// theorem, giving a signed volume contribution per polygon edge.
    pub fn line(&self, a: &Point, b: &Point, n: usize, integrate: bool) -> (Vec<Q>, Q) {
        debug_assert!(n >= self.degree() && n <= 12);
        let f = Basis::new(a, b, n);
        let den = &self.den * &f.den;
        let mut sums = vec![I::zero(); n + 1];
        let mut by_degree = vec![I::zero(); n + 1];
        let w = (0..=n)
            .map(|k| factorial(n) / choose(n, k))
            .collect::<Vec<_>>();
        for (&(i, j), v) in &self.p {
            let m = i + j;
            let coeff = v * &f.pad[m];
            // Bernstein numerators of x^i y^j, elevated to degree n.
            let mut raw = vec![I::zero(); m + 1];
            for r in 0..=i {
                for s in 0..=j {
                    raw[r + s] += &f.x[i][r] * &f.y[j][s]
                }
            }
            for (k, t) in raw.into_iter().enumerate() {
                if t.is_zero() {
                    continue;
                }
                let t = t * &coeff;
                for u in 0..=n - m {
                    let term = &t * (choose(n - m, u) * w[k + u]);
                    sums[k + u] += &term;
                    if integrate {
                        by_degree[m] += term
                    }
                }
            }
        }
        let den = den * factorial(n);
        let volume = if integrate {
            let fac = factorial(n + 2);
            let acc: I = by_degree
                .iter()
                .enumerate()
                .map(|(m, v)| v * (fac / (m + 2) as i64))
                .sum();
            cross(a, b) * Q::new(acc, &den * (n + 1) * fac)
        } else {
            int(0)
        };
        (
            sums.into_iter()
                .map(|v| Q::new_raw(v, den.clone()))
                .collect(),
            volume,
        )
    }
    pub fn net(&self, a: &Point, b: &Point, n: usize) -> Vec<Vec<Q>> {
        debug_assert!(n >= self.degree() && n <= 12);
        let f = Basis::new(a, b, n);
        let d = &self.den * &f.den * factorial(n) * factorial(n);
        let x = f.elevate(&f.x, n);
        let y = f.elevate(&f.y, n);
        let mut m = vec![vec![I::zero(); n + 1]; n + 1];
        for (&(i, j), c) in &self.p {
            let v = c * &f.pad[i + j];
            for k in 0..=n {
                m[k][j] += &v * &x[i][k]
            }
        }
        m.into_iter()
            .map(|row| {
                (0..=n)
                    .map(|k| {
                        let v = row.iter().zip(&y).map(|(a, b)| a * &b[k]).sum();
                        Q::new_raw(v, d.clone())
                    })
                    .collect()
            })
            .collect()
    }
}

struct Basis {
    x: Vec<Vec<I>>,
    y: Vec<Vec<I>>,
    pad: Vec<I>,
    den: I,
}
impl Basis {
    fn new(a: &Point, b: &Point, n: usize) -> Self {
        let d = a.iter().chain(b).fold(I::one(), |mut d, p| {
            d *= Q::new(d.clone(), p.denom().clone()).denom();
            d
        });
        let axis = |i: usize| {
            let x = a[i].numer() * (&d / a[i].denom());
            let y = b[i].numer() * (&d / b[i].denom());
            let powers = |v: I| (0..=n).map(|k| v.pow(k as u32)).collect::<Vec<_>>();
            let x = powers(x);
            let y = powers(y);
            (0..=n)
                .map(|m| (0..=m).map(|k| &x[m - k] * &y[k] * choose(m, k)).collect())
                .collect()
        };
        Self {
            x: axis(0),
            y: axis(1),
            pad: (0..=n).map(|i| d.pow((n - i) as u32)).collect(),
            den: d.pow(n as u32),
        }
    }
    fn elevate(&self, axis: &[Vec<I>], n: usize) -> Vec<Vec<I>> {
        axis.iter()
            .enumerate()
            .map(|(m, row)| {
                (0..=n)
                    .map(|i| {
                        let num: I = row
                            .iter()
                            .enumerate()
                            .filter(|(k, _)| *k <= i)
                            .map(|(k, v)| v * choose(n - m, i - k))
                            .sum();
                        num * (factorial(n) / choose(n, i))
                    })
                    .collect()
            })
            .collect()
    }
}
