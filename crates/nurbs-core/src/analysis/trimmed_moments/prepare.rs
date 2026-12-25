//! Every strip belongs to exactly one knot rectangle except for bounded
//! residual intervals around nonlinear trim crossings. No sampling chooses
//! the side of a knot or the role of a loop.
use super::{
    Patch, Result, check,
    coefficients::{Checked, Net, chart, strip},
    integrand::{Chart, Strip},
    numeric_err, resource,
};
use crate::{
    core::{
        bounded_rational::Work,
        exact_curve_arithmetic::{Refusal, clamp_curve_net},
    },
    curve::Curve,
    surface::Surface,
};
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};

/// A joint wider than this share of the chart is a missing edge, not a rounded corner.
const JOINT_SHARE: f64 = 1e-3;

pub(super) struct Prepared {
    pub charts: Vec<Chart>,
    pub strips: Vec<Strip>,
    pub work: Work,
    pub limit: usize,
    /// Largest model-space distance a straight UV joint may bridge.
    pub joint: f64,
    pub joints: usize,
    pub widest: f64,
}

struct Axis {
    knots: Vec<f64>,
    exact: Vec<Q>,
}
impl Axis {
    fn from(knots: &[f64], degree: usize, w: &mut Work) -> Checked<Self> {
        let mut knots = knots[degree..knots.len() - degree].to_vec();
        knots.dedup();
        let exact = knots
            .iter()
            .map(|&k| w.lift(k))
            .collect::<std::result::Result<_, _>>()?;
        Ok(Self { knots, exact })
    }
}
struct Grid<'a> {
    surface: &'a Surface,
    u: Axis,
    v: Axis,
    start: usize,
}
fn hull(path: &Net, axis: usize, w: &mut Work) -> Checked<[Q; 2]> {
    let mut lo = w.op(&path[0][axis], &path[0][2], |a, b| a / b)?;
    let mut hi = lo.clone();
    for pole in path.iter().skip(1) {
        let x = w.op(&pole[axis], &pole[2], |a, b| a / b)?;
        if x < lo {
            lo = x;
        } else if x > hi {
            hi = x;
        }
    }
    Ok([lo, hi])
}
fn split(mut path: Net, t: Q, w: &mut Work) -> Checked<(Net, Net)> {
    let mut right = Vec::with_capacity(path.len());
    for i in 1..path.len() {
        right.push(path[path.len() - 1].clone());
        for j in (i..path.len()).rev() {
            let (a, b) = path.split_at_mut(j);
            for (x, y) in b[0].iter_mut().zip(&a[j - 1]) {
                let d = w.op(x, y, |s, q| s - q)?;
                let r = w.op(&d, &t, |s, q| s * q)?;
                *x = w.op(y, &r, |s, q| s + q)?;
            }
        }
    }
    right.push(path[path.len() - 1].clone());
    right.reverse();
    Ok((path, right))
}
fn cut(path: &Net, axis: usize, k: &Q, w: &mut Work) -> Checked<Q> {
    if path.len() != 2 {
        return Ok(Q::new(1.into(), 2.into()));
    }
    let mut residual = |p: &Vec<Q>| -> Checked<Q> {
        let y = w.op(&p[2], k, |a, b| a * b)?;
        Ok(w.op(&p[axis], &y, |a, b| a - b)?)
    };
    let l = residual(&path[0])?;
    let h = residual(&path[1])?;
    let d = w.op(&l, &h, |a, b| a - b)?;
    if d.is_zero() {
        return Err(Refusal::InvalidOutput);
    }
    let t = w.op(&l, &d, |a, b| a / b)?;
    if t <= Q::zero() || t >= Q::one() {
        return Err(Refusal::InvalidOutput);
    }
    Ok(t)
}

/// Parameters just before and after the knot crossing of a nonlinear path, so the
/// certified residual interval is reached in one step instead of forty bisections.
/// The rounded root only proposes where to split: both outer pieces are tested again.
fn isolate(path: &Net, axis: usize, k: &Q, w: &mut Work) -> Checked<Option<[Q; 2]>> {
    const GRID: f64 = (1u64 << 43) as f64;
    let mut residual = Vec::with_capacity(path.len());
    for p in path {
        let y = w.op(&p[2], k, |a, b| a * b)?;
        let r = w.op(&p[axis], &y, |a, b| a - b)?;
        residual.push(r.to_f64().ok_or(Refusal::InvalidOutput)?);
    }
    let value = |t: f64| {
        let mut p = residual.clone();
        for n in (1..p.len()).rev() {
            for i in 0..n {
                p[i] += t * (p[i + 1] - p[i]);
            }
        }
        p[0]
    };
    let start = residual[0];
    if start * residual[residual.len() - 1] >= 0. {
        return Ok(None);
    }
    let (mut lo, mut hi) = (0f64, 1f64);
    for _ in 0..60 {
        let mid = lo.midpoint(hi);
        if (value(mid) < 0.) == (start < 0.) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let cell = (lo.midpoint(hi) * GRID).round();
    let at = |x: f64| Q::new((x.clamp(0., GRID) as u64).into(), (1u64 << 43).into());
    Ok(Some([at(cell - 1.), at(cell + 1.)]))
}

impl Prepared {
    fn push_span(&mut self, grid: &Grid<'_>, source: Net) -> Checked<()> {
        let mut stack = vec![(source, 0)];
        while let Some((path, depth)) = stack.pop() {
            let u = hull(&path, 0, &mut self.work)?;
            let v = hull(&path, 1, &mut self.work)?;
            let axes = [(&grid.u, &u), (&grid.v, &v)];
            let outside = axes
                .iter()
                .any(|(a, [l, h])| l < &a.exact[0] || h > &a.exact[a.exact.len() - 1]);
            if outside && (depth >= 42 || path.len() == 2) {
                return Err(Refusal::InvalidOutput);
            }
            let crossing = axes.iter().enumerate().find_map(|(k, (a, [l, h]))| {
                let i = a.exact.partition_point(|x| x <= l);
                a.exact.get(i).filter(|x| *x < h).map(|x| (k, x))
            });
            if outside || (depth < 42 && crossing.is_some()) {
                if let (false, Some((axis, k)), true) = (outside, crossing, path.len() > 2)
                    && let Some([a, b]) = isolate(&path, axis, k, &mut self.work)?
                {
                    let mut rest = path;
                    if b < Q::one() {
                        let (left, right) = split(rest, b.clone(), &mut self.work)?;
                        stack.push((right, depth + 1));
                        rest = left;
                    }
                    let mut outer = None;
                    if a > Q::zero() {
                        let t = self.work.op(&a, &b, |x, y| x / y)?;
                        let (left, right) = split(rest, t, &mut self.work)?;
                        outer = Some(left);
                        rest = right;
                    }
                    stack.push((rest, 42));
                    stack.extend(outer.map(|left| (left, depth + 1)));
                    continue;
                }
                let t = match crossing {
                    Some((axis, k)) if !outside => cut(&path, axis, k, &mut self.work)?,
                    _ => Q::new(1.into(), 2.into()),
                };
                let (left, right) = split(path, t, &mut self.work)?;
                stack.push((right, depth + 1));
                stack.push((left, depth + 1));
                continue;
            }
            if v[0] == v[1] {
                continue;
            }
            let clipped = crossing.is_some();
            for (j, b) in grid.v.exact.windows(2).enumerate() {
                if v[1] <= b[0] || v[0] >= b[1] {
                    continue;
                }
                for (i, a) in grid.u.exact.windows(2).enumerate() {
                    if u[1] <= a[0] {
                        break;
                    }
                    if self.strips.len() >= self.limit {
                        return Err(Refusal::ResourceLimit);
                    }
                    let index = grid.start + i * (grid.v.exact.len() - 1) + j;
                    self.strips.push(strip(
                        index,
                        path.clone(),
                        [[&a[0], &a[1]], [&b[0], &b[1]]],
                        u[0] >= a[1],
                        clipped,
                        &mut self.work,
                    )?);
                }
            }
        }
        Ok(())
    }

    /// Closes a corner whose pcurves meet only within the model tolerance.
    fn join(&mut self, grid: &Grid<'_>, a: &[Q; 2], b: &[Q; 2]) -> Checked<()> {
        if a == b {
            return Ok(());
        }
        let float = |q: &[Q; 2]| Some([q[0].to_f64()?, q[1].to_f64()?]);
        let (Some(from), Some(to)) = (float(a), float(b)) else {
            return Err(Refusal::DifferentDefinition);
        };
        for (axis, k) in [&grid.u.knots, &grid.v.knots].into_iter().enumerate() {
            let width = k[k.len() - 1] - k[0];
            if (from[axis] - to[axis]).abs() > JOINT_SHARE * width {
                return Err(Refusal::DifferentDefinition);
            }
        }
        let point = |q: [f64; 2]| {
            let at = grid.surface.evaluate(q[0], q[1]);
            at.map(|e| e.point).map_err(|_| Refusal::InvalidOutput)
        };
        let gap = point(from)?
            .iter()
            .zip(&point(to)?)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt();
        if self.joint <= 0. || gap.is_nan() || gap > self.joint {
            return Err(Refusal::DifferentDefinition);
        }
        self.joints += 1;
        self.widest = self.widest.max(gap);
        let pole = |q: &[Q; 2]| vec![q[0].clone(), q[1].clone(), Q::one()];
        self.push_span(grid, vec![pole(a), pole(b)])
    }

    fn read_loop(&mut self, grid: &Grid<'_>, curves: &[&Curve]) -> Checked<()> {
        let mut start = None;
        let mut end = None;
        for c in curves {
            for interval in c.knots[c.degree..c.knots.len() - c.degree].windows(2) {
                if interval[0] == interval[1] {
                    continue;
                }
                let (net, _) = clamp_curve_net(c, [interval[0], interval[1]], &mut self.work)?;
                if net.len() != c.degree + 1 {
                    return Err(Refusal::InvalidOutput);
                }
                let mut uv = |i: usize| -> Checked<[Q; 2]> {
                    let p = &net[i];
                    Ok([
                        self.work.op(&p[0], &p[2], |x, y| x / y)?,
                        self.work.op(&p[1], &p[2], |x, y| x / y)?,
                    ])
                };
                let (from, to) = (uv(0)?, uv(c.degree)?);
                if let Some(end) = &end {
                    self.join(grid, end, &from)?;
                }
                start.get_or_insert(from);
                end = Some(to);
                self.push_span(grid, net)?;
            }
        }
        match (&end, &start) {
            (Some(end), Some(start)) => self.join(grid, end, start),
            _ => Err(Refusal::DifferentDefinition),
        }
    }

    fn read(&mut self, p: &Patch<'_>, origin: [f64; 3]) -> Checked<()> {
        let s = p.surface;
        let w = &mut self.work;
        let origin = [w.lift(origin[0])?, w.lift(origin[1])?, w.lift(origin[2])?];
        let u = Axis::from(&s.knots_u, s.degree_u, w)?;
        let v = Axis::from(&s.knots_v, s.degree_v, w)?;
        let start = self.charts.len();
        if start + (u.knots.len() - 1) * (v.knots.len() - 1) > self.limit {
            return Err(Refusal::ResourceLimit);
        }
        for a in u.knots.windows(2) {
            for b in v.knots.windows(2) {
                self.charts
                    .push(chart(s, [a[0], a[1], b[0], b[1]], p.reversed, &origin, w)?);
            }
        }
        let grid = Grid {
            surface: s,
            u,
            v,
            start,
        };
        for wire in &p.loops {
            self.read_loop(&grid, wire)?;
        }
        Ok(())
    }

    pub fn add(&mut self, p: &Patch<'_>, origin: [f64; 3]) -> Result<()> {
        let s = p.surface;
        s.validate()?;
        check(
            !p.loops.is_empty() && s.control_points[0][0].len() == 3,
            "A boundary chart needs UV loops and a 3D surface",
        )?;
        check(
            s.degree_u <= 12 && s.degree_v <= 12 && !s.periodic_u && !s.periodic_v,
            "Expected a clamped chart through degree twelve",
        )?;
        let clamped = |k: &[f64], d: usize| k[0] == k[d] && k[k.len() - 1] == k[k.len() - 1 - d];
        check(
            clamped(&s.knots_u, s.degree_u) && clamped(&s.knots_v, s.degree_v),
            "Clamped chart endpoints required",
        )?;
        for c in p.loops.iter().flatten() {
            c.validate()?;
            check(
                !c.periodic
                    && clamped(&c.knots, c.degree)
                    && c.control_points[0].len() == 2
                    && c.degree <= 12,
                "Expected clamped nonperiodic 2D boundary curves through degree twelve",
            )?;
        }
        self.read(p, origin).map_err(|e| match e {
            Refusal::ResourceLimit => {
                resource("Knot subdivision or exact boundary preparation exceeded its budget")
            }
            Refusal::DifferentDefinition => {
                crate::input("Boundary pcurves must close exactly in UV")
            }
            _ => numeric_err("Could not enclose the boundary in the active surface chart"),
        })
    }
}
