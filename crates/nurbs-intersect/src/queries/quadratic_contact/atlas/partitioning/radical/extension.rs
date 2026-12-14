//! Arithmetic at a quadratic strip boundary. Both coordinates are carried
//! in Q(sqrt(d)). A second radical which does not belong to this extension
//! must not be guessed from its midpoint.
use super::*;
type Pair = [Q; 2];

fn rational_root(x: &Q) -> Option<Q> {
    let (a, b) = sqrt(x)?;
    (a == b).then_some(a)
}
struct Field<'a>(&'a Q);
impl Field<'_> {
    fn inject(&self, h: &Height) -> Option<Pair> {
        let b = rational_root(&(&h.radicand / self.0))?;
        Some([h.center.clone(), if h.negative { -b } else { b }])
    }
    fn export(&self, [a, b]: Pair) -> Option<Height> {
        Height::new(a, &b * &b * self.0, b.is_negative())
    }
    fn positive(&self, [a, b]: &Pair) -> bool {
        if a.is_zero() || b.is_zero() || a.signum() == b.signum() {
            return (a + b).is_positive();
        }
        if a.is_positive() {
            a * a > b * b * self.0
        } else {
            a * a < b * b * self.0
        }
    }
    fn mul(&self, [a, b]: &Pair, [u, v]: &Pair) -> Pair {
        [a * u + b * v * self.0, a * v + b * u]
    }
    fn div(&self, x: &Pair, [a, b]: &Pair) -> Option<Pair> {
        let d = a * a - b * b * self.0;
        if d.is_zero() {
            return None;
        }
        Some(self.mul(x, &[a / &d, -b / d]))
    }
    fn root(&self, [a, b]: &Pair) -> Option<Pair> {
        if b.is_zero() {
            if let Some(v) = rational_root(a) {
                return Some([v, Q::zero()]);
            }
            return Some([Q::zero(), rational_root(&(a / self.0))?]);
        }
        let norm = rational_root(&(a * a - b * b * self.0))?;
        for d in [a + &norm, a - &norm] {
            let Some(u) = rational_root(&(d / int(2))) else {
                continue;
            };
            if u.is_zero() {
                continue;
            }
            let y = [u.clone(), b / (&u + &u)];
            if self.mul(&y, &y) == [a.clone(), b.clone()] {
                return Some(if self.positive(&y) { y } else { y.map(|v| -v) });
            }
        }
        None
    }
    fn at(&self, p: &Poly, x: &Pair) -> Pair {
        p.iter().rev().fold([Q::zero(), Q::zero()], |v, c| {
            let [a, b] = self.mul(x, &v);
            [a + c, b]
        })
    }
    fn grid(&self, g: &Grid, uv: &[Pair; 2]) -> Pair {
        g.0.iter().rev().fold([Q::zero(), Q::zero()], |v, row| {
            let [a, b] = self.mul(&uv[0], &v);
            let [c, d] = self.at(row, &uv[1]);
            [a + c, b + d]
        })
    }
}

impl Height {
    pub fn ordinate(&self, law: &Branch) -> Option<Self> {
        if self.radicand.is_zero() {
            return law.height(&self.center);
        }
        let f = Field(&self.radicand);
        let x = f.inject(self)?;
        let m = f.div(&f.at(&law.num, &x), &f.at(&law.den, &x))?;
        if let Some(r) = &law.radical {
            let [a, b] = f.root(&f.at(&r.square, &x))?;
            let [u, v] = m;
            return f.export(if r.negative {
                [u - a, v - b]
            } else {
                [u + a, v + b]
            });
        }
        f.export(m)
    }
    pub fn offset(&self, r: &Radical) -> Option<Q> {
        if self.radicand.is_zero() {
            let (a, b) = sqrt(&value(&r.square, &self.center))?;
            return Some((a + b) / int(2));
        }
        let f = Field(&self.radicand);
        let s = f.at(&r.square, &f.inject(self)?);
        Some(f.export(f.root(&s)?)?.value())
    }
}

/// Evaluate original homogeneous carriers at the same exact vertex for
/// every incident trim, including a vertical tangent and a knot boundary.
pub(in super::super) fn images(
    sheets: &[Vec<Piece>],
    cell: usize,
    axis: usize,
    x: &Height,
    y: &Height,
) -> Option<Vec<Vec<f64>>> {
    let d = if x.radicand.is_zero() {
        &y.radicand
    } else {
        &x.radicand
    };
    let f = Field(d);
    let mut uv = [f.inject(x)?, f.inject(y)?];
    if axis == 0 {
        uv.swap(0, 1);
    }
    sheets
        .iter()
        .map(|p| {
            let h = p[cell].h.each_ref().map(|g| f.grid(g, &uv));
            if !f.positive(&h[3]) {
                return None;
            }
            h[..3]
                .iter()
                .map(|v| {
                    let q = f.div(v, &h[3])?;
                    f.export(q)?.value().to_f64()
                })
                .collect()
        })
        .collect()
}
