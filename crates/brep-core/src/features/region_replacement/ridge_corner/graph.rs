//! The chart coordinates are world X,Y. Choose dyadic grid steps that
//! make both stored coordinate functions exactly affine, even when the
//! degree does not divide an arbitrary binary span. The other coordinate
//! is compared to the exact polynomial before issuing storage bounds.
use super::*;

#[derive(Default, Debug)]
pub(super) struct ErrorBounds {
    pub position: f64,
    pub gradient: f64,
    pub hessian: f64,
    pub edge: f64,
    pub xy_shift: f64,
}
impl ErrorBounds {
    pub fn update(&mut self, rhs: &Self) {
        self.position = self.position.max(rhs.position);
        self.gradient = self.gradient.max(rhs.gradient);
        self.hessian = self.hessian.max(rhs.hessian);
        self.edge = self.edge.max(rhs.edge);
        self.xy_shift = self.xy_shift.max(rhs.xy_shift);
    }
}

pub(super) fn world(d: &Domain, x: &Point) -> Result<[f64; 2]> {
    let p = plus(&d.origin, x);
    Ok([real(&p[0])?, real(&p[1])?])
}

fn stored(x: &Q) -> Result<(f64, f64)> {
    let f = real(x)?;
    let lo = f.next_down();
    let hi = f.next_up();
    require(
        lo.is_finite() && hi.is_finite() && q(lo) <= *x && q(hi) >= *x,
        "Unbounded rounding of a ridge coordinate",
    )?;
    Ok((f, (hi - f).max(f - lo)))
}

fn grid(points: &Ring, d: &Domain, k: usize, n: usize) -> Result<Vec<f64>> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in points {
        let u = real(&(&p[k] + &d.origin[k]))?;
        lo = lo.min(u);
        hi = hi.max(u);
    }
    require(
        hi - lo > d.spec.tolerance_mm * 4.,
        "Sub-tolerance ridge chart",
    )?;
    let mag = lo.abs().max(hi.abs());
    let tick = 4. * (mag.next_up() - mag);
    let a = (lo / tick).floor() - 2.;
    let delta = (((hi / tick).ceil() + 2. - a) / n as f64).ceil();
    let samples = (0..=n)
        .map(|i| (a + delta * i as f64) * tick)
        .collect::<Vec<_>>();
    let start = q(samples[0]);
    let step = q(samples[n]) - &start;
    require(
        samples
            .iter()
            .enumerate()
            .all(|(i, &v)| (q(v) - &start) * int(n as i64) == &step * int(i as i64)),
        "Inexact ridge chart abscissae",
    )?;
    Ok(samples)
}
fn knots(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    [vec![x[0]; n], vec![x[n - 1]; n]].concat()
}
fn index_abs(values: &[Vec<f64>]) -> f64 {
    values.iter().flatten().map(|x| x.abs()).fold(0., f64::max)
}
fn diff(p: &[Vec<f64>], k: usize, f: f64) -> Vec<Vec<f64>> {
    let a = p.len() - usize::from(k == 0);
    let b = p[0].len() - usize::from(k == 1);
    (0..a)
        .map(|i| {
            (0..b)
                .map(|j| (p[i + usize::from(k == 0)][j + usize::from(k == 1)] - p[i][j]) * f)
                .collect()
        })
        .collect()
}
fn plus_up(a: f64, b: f64) -> f64 {
    (a + b).next_up()
}
fn times(a: f64, b: f64) -> f64 {
    (a * b).next_up()
}
fn errors(p: &[Vec<f64>], max_step: f64, err: f64, offset: f64) -> Result<ErrorBounds> {
    // Bound the first three derivatives of the ideal polynomial and
    // roundoff of the corresponding stored derivatives by Bernstein hulls.
    let n = p.len() - 1;
    let mut ext = [0.; 4];
    let mut loss = [0.; 4];
    loss[0] = err;
    let mut row = vec![p.to_vec()];
    let mut rounding = err;
    for order in 1..=3.min(n * 2) {
        let mut next = Vec::new();
        let mut upper: f64 = 0.;
        for values in row {
            for axis in 0..2 {
                let len = if axis == 0 {
                    values.len()
                } else {
                    values[0].len()
                };
                if len < 2 {
                    continue;
                }
                // Differences are unscaled here. Account separately for
                // each floating subtraction and the original pole errors.
                let v = diff(&values, axis, 1.);
                upper = upper.max(index_abs(&v));
                next.push(v);
            }
        }
        let ulp = upper.next_up() - upper;
        rounding = plus_up(times(2., rounding), ulp);
        let factor = (0..order).fold(1., |a, _| times(a, max_step));
        ext[order] = times(plus_up(upper, rounding), factor);
        loss[order] = times(times((1 << order) as f64, err), factor);
        row = next;
    }
    let bound = |i: usize| plus_up(loss[i], times(offset, ext[i + 1]));
    let b = ErrorBounds {
        position: bound(0),
        gradient: bound(1),
        hessian: bound(2),
        edge: 0.,
        xy_shift: offset,
    };
    require(
        [b.position, b.gradient, b.hessian]
            .iter()
            .all(|x| x.is_finite()),
        "Ridge jet bound overflow",
    )?;
    Ok(b)
}

pub(super) fn surface(d: &Domain, c: &Chart) -> Result<(Surface, ErrorBounds)> {
    let n = c.z.degree().max(1);
    require(n <= 12, "Ridge polynomial outside admitted degree")?;
    let bounds = if c.support.is_some() {
        &d.ring
    } else {
        &c.poly
    };
    let x = grid(bounds, d, 0, n)?;
    let y = grid(bounds, d, 1, n)?;
    let local = |i| [q(x[i]) - &d.origin[0], q(y[i]) - &d.origin[1]];
    let z = c.z.net(&local(0), &local(n), n);
    let mut shifted: f64 = 0.;
    for a in &c.poly {
        let p = plus(a, &d.origin);
        shifted = shifted.max(plus_up(stored(&p[0])?.1, stored(&p[1])?.1));
    }
    let mut height = vec![vec![0.; n + 1]; n + 1];
    let mut cp = vec![vec![Vec::new(); n + 1]; n + 1];
    let mut err: f64 = 0.;
    for i in 0..=n {
        for j in 0..=n {
            let (h, e) = stored(&z[i][j])?;
            err = err.max(e);
            cp[i][j] = vec![x[i], y[j], h];
            height[i][j] = h;
        }
    }
    let max_step = (1. / (x[1] - x[0]).min(y[1] - y[0])).next_up();
    let bound = errors(&height, max_step, err, shifted)?;
    let surface = Surface {
        degree_u: n,
        degree_v: n,
        knots_u: knots(&x),
        knots_v: knots(&y),
        control_points: cp,
        weights: vec![vec![1.; n + 1]; n + 1],
        periodic_u: false,
        periodic_v: false,
    };
    Ok((surface, bound))
}

pub(super) fn boundary(d: &Domain, p: &Poly, a: &Point, b: &Point) -> Result<(Curve, Q, f64)> {
    let mut degree = p.degree().max(1);
    let (mut coeff, v) = p.line(a, b, degree, true);
    // The polynomial on the boundary can have much lower degree than
    // the chart. Undo exact Bernstein elevations, never fit samples.
    while degree > 1 {
        let mut reduced = vec![coeff[0].clone()];
        for i in 1..degree {
            reduced.push(
                (&coeff[i] * int(degree as i64) - &reduced[i - 1] * int(i as i64))
                    / int((degree - i) as i64),
            );
        }
        if reduced[degree - 1] != coeff[degree] {
            break;
        }
        degree -= 1;
        coeff = reduced;
    }
    let mut cp = Vec::new();
    let mut err: f64 = 0.;
    for (i, z) in coeff.iter().enumerate() {
        let t = int(i as i64) / int(degree as i64);
        let pos = plus(&d.origin, &plus(a, &mul(&minus(b, a), &t)));
        let (x, s) = stored(&pos[0])?;
        let (y, r) = stored(&pos[1])?;
        let (z, u) = stored(z)?;
        err = err.max(plus_up(plus_up(s, r), u));
        cp.push(vec![x, y, z]);
    }
    let c = Curve {
        degree,
        control_points: cp,
        knots: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
        weights: vec![1.; degree + 1],
        periodic: false,
    };
    Ok((c, v, err))
}

pub(super) fn arm(s: &Surface, p: [f64; 2], target: f64, tol: f64) -> Result<[f64; 2]> {
    use nurbs_core::{curve_differential::Side, surface_shape_operator as shape};
    let t = shape::at(s, p, [Side::Automatic; 2])?
        .tensor
        .ok_or_else(|| fail("Unresolved arm curvature"))?;
    let [a, b] =
        shape::absolute_spectral_bounds(t)?.ok_or_else(|| fail("Unresolved ridge spectrum"))?;
    require(a > 0., "Unresolved ridge sign")?;
    let r = [(1. / b).next_down(), (1. / a).next_up()];
    require(
        r[0] >= (target - tol).next_up() && r[1] <= (target + tol).next_down(),
        "Saved strip radius outside tolerance",
    )?;
    Ok(r)
}
