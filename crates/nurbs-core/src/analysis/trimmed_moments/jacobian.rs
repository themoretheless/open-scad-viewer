//! Bound the square of the area element as one polynomial divided by
//! W^8. Collecting all like powers before evaluating interval jets avoids
//! the dependency loss from repeatedly evaluating the same denominator.
use super::{
    I, Result,
    integrand::Chart,
    jet::{Jet, ZERO},
};
type Poly = Vec<Vec<I>>;

fn shift(row: &mut [I], origin: f64) -> Result<()> {
    // p(x+origin) by synthetic division.
    if origin == 0. {
        return Ok(());
    }
    for i in (1..row.len()).rev() {
        for j in i..row.len() {
            row[j - 1] = row[j - 1].add(row[j].mul(I::point(origin))?)?;
        }
    }
    Ok(())
}

fn centred<const M: usize>(
    net: &[Vec<[I; M]>],
    k: usize,
    swap: bool,
    origin: [f64; 2],
) -> Result<Poly> {
    let mut p: Poly = net
        .iter()
        .map(|r| r.iter().map(|c| c[k]).collect())
        .collect();
    for row in &mut p {
        shift(row, origin[usize::from(!swap)])?;
    }
    let mut t: Poly = (0..p[0].len())
        .map(|i| p.iter().map(|r| r[i]).collect())
        .collect();
    for row in &mut t {
        shift(row, origin[usize::from(swap)])?;
    }
    if swap {
        Ok(t)
    } else {
        for (j, col) in t.iter().enumerate() {
            for (i, x) in col.iter().enumerate() {
                p[i][j] = *x;
            }
        }
        Ok(p)
    }
}
fn derivative(p: &Poly, axis: usize) -> Result<Poly> {
    let (du, dv) = (1 - axis, axis);
    let mut q = vec![vec![ZERO; (p[0].len() - dv).max(1)]; (p.len() - du).max(1)];
    for (i, row) in p.iter().enumerate().skip(du) {
        for (j, c) in row.iter().enumerate().skip(dv) {
            q[i - du][j - dv] = c.mul(I::point([i, j][axis] as f64))?;
        }
    }
    Ok(q)
}

fn combine(p: &mut Poly, a: &Poly, b: &Poly, negative: bool) -> Result<()> {
    let d = a.len() + b.len() - 1;
    let e = a[0].len() + b[0].len() - 1;
    if d > p.len() {
        p.resize(d, Vec::new());
    }
    let width = e.max(p[0].len());
    for row in &mut *p {
        if row.len() < width {
            row.resize(width, ZERO);
        }
    }
    for (i, r) in a.iter().enumerate() {
        for (j, &x) in r.iter().enumerate() {
            if x == ZERO {
                continue;
            }
            for (out, s) in p[i..].iter_mut().zip(b) {
                for (v, &y) in out[j..].iter_mut().zip(s) {
                    if y != ZERO {
                        let z = x.mul(y)?;
                        *v = if negative { v.sub(z)? } else { v.add(z)? };
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) struct Area(Poly, [f64; 2]);
impl Area {
    pub(super) fn prepare(c: &Chart) -> Result<Option<Self>> {
        let sizes = [c.net.len(), c.net[0].len()];
        // Quadratic patches and ruled ones (cylinders, cones) with varying weights.
        if !matches!(sizes, [3, 3] | [3, 2] | [2, 3]) || c.weights.lo == 1. {
            return Ok(None);
        }
        // Around the low-weight end of a monotone quadratic most
        // coefficients reinforce instead of cancelling at a pole.
        // Otherwise centre the expansion at the span midpoint.
        let anchor = |a: I, b: I| {
            let start = a.lo;
            let end = a.hi + 2. * b.hi;
            if start >= 0. && end > 0. {
                0.
            } else if start < 0. && end <= 0. {
                1.
            } else {
                0.5
            }
        };
        let o = [
            anchor(c.net[1][0][3], c.net.get(2).map_or(ZERO, |r| r[0][3])),
            anchor(c.net[0][1][3], c.net[0].get(2).map_or(ZERO, |p| p[3])),
        ];
        let w = centred(&c.net, 3, false, o)?;
        let tangent = |axis: usize| -> Result<Vec<Poly>> {
            let dw = derivative(&w, axis)?;
            let mut out = Vec::with_capacity(3);
            for k in 0..3 {
                let x = match &c.reduced[1 - axis] {
                    Some(span) => centred(&span.net, k, axis == 0, o)?,
                    None => centred(&c.net, k, false, o)?,
                };
                let mut component = Vec::new();
                combine(&mut component, &w, &derivative(&x, axis)?, false)?;
                combine(&mut component, &x, &dw, true)?;
                out.push(component);
            }
            Ok(out)
        };
        let (u, v) = (tangent(0)?, tangent(1)?);
        let mut squared = Vec::new();
        for i in 0..3 {
            let j = (i + 1) % 3;
            let mut n = Vec::new();
            combine(&mut n, &u[i], &v[j], false)?;
            combine(&mut n, &u[j], &v[i], true)?;
            combine(&mut squared, &n, &n, false)?;
        }
        Ok(Some(Self(squared, o)))
    }

    pub(super) fn jacobian<const N: usize>(
        &self,
        u: Jet<N>,
        v: Jet<N>,
        w: Jet<N>,
    ) -> Result<(Jet<N>, bool)> {
        let (u, v) = (
            u.sub(Jet::constant(I::point(self.1[0])))?,
            v.sub(Jet::constant(I::point(self.1[1])))?,
        );
        // On an iso-parametric strip one argument is constant in
        // the chosen jet direction. Contract it with scalar interval
        // arithmetic before building the one-dimensional Taylor jet.
        let mut p = Jet::constant(ZERO);
        let fixed = |x: &Jet<N>| x.0[1..].iter().all(|&d| d == ZERO);
        if fixed(&v) {
            for row in self.0.iter().rev() {
                let mut x = ZERO;
                for &a in row.iter().rev() {
                    x = x.mul(v.0[0])?.add(a)?;
                }
                p = p.mul(u)?.add(Jet::constant(x))?;
            }
        } else if fixed(&u) {
            for j in (0..self.0[0].len()).rev() {
                let mut x = ZERO;
                for r in self.0.iter().rev() {
                    x = x.mul(u.0[0])?.add(r[j])?;
                }
                p = p.mul(v)?.add(Jet::constant(x))?;
            }
        } else {
            for row in self.0.iter().rev() {
                let mut x = Jet::constant(ZERO);
                for &a in row.iter().rev() {
                    x = x.mul(v)?.add(Jet::constant(a))?;
                }
                p = p.mul(u)?.add(x)?;
            }
        }
        let (n, ok) = p.sqrt()?;
        Ok((n.div(w)?.div(w)?.div(w)?.div(w)?, ok))
    }
}
