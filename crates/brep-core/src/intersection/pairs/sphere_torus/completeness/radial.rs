//! Distance between bodies separated by an infinite cylindrical surface.
//!
//! Let P be any two-row linear map. The function p -> |P(p-c)| is constant
//! on lines parallel to ker P, so its max AND min on a bounded solid are
//! attained on its boundary. A gap between radial intervals divided by an
//! upper bound on |P| proves clearance, regardless of nesting or orientation.
//! Proposed frames need not be exact axes of revolution.
use super::{Bern2, Interval as I, Model, Result, local_coordinates, projection};
use crate::face_domain::{FaceDomain, active_coedge_pcurves};
use nurbs_core::{
    curve::Curve,
    surface::Surface,
    trim_domain::{Location, exact_loop_joins},
};
use nurbs_intersect::vec3::{add, dot, norm, scale, sub};

type V = [f64; 3];
type UV = [I; 2];
#[derive(Clone, Copy)]
struct Frame {
    origin: V,
    rows: [V; 2],
    norm_bound: f64,
}

impl Frame {
    fn from_ring(m: &Model, wire: usize) -> Result<Option<Self>> {
        let edges = &m.loops[wire].coedges;
        if edges.len() != 4 {
            return Ok(None);
        }
        let mut p = [[0.; 3]; 4];
        for (i, e) in edges.iter().enumerate() {
            let edge = &m.edges[e.edge];
            p[i] = m.vertices[edge.vertices[usize::from(e.reversed)]].point;
        }
        let u = sub(p[2], p[0]);
        let v = sub(p[3], p[1]);
        if norm(u) <= m.tolerance_mm {
            return Ok(None);
        }
        let x = scale(u, 1. / norm(u));
        let t = sub(v, scale(x, dot(v, x)));
        if norm(t) <= m.tolerance_mm {
            return Ok(None);
        }
        let y = scale(t, 1. / norm(t));
        let origin = scale(add(p[0], p[2]), 0.5);
        if !x.iter().chain(&y).chain(&origin).all(|a| a.is_finite()) {
            return Ok(None);
        }
        // Max absolute row sum of P P^T bounds its spectral radius.
        let xy = projection(&x, [0.; 3], y)?;
        let diag = projection(&x, [0.; 3], x)?
            .hi
            .max(projection(&y, [0.; 3], y)?.hi);
        let norm_bound = (diag + xy.lo.abs().max(xy.hi.abs()))
            .next_up()
            .sqrt()
            .next_up();
        Ok(Some(Self {
            origin,
            rows: [x, y],
            norm_bound,
        }))
    }
}

struct Budget {
    used: usize,
    limit: usize,
    exhausted: bool,
}
impl Budget {
    fn take(&mut self, n: usize) -> bool {
        if n > self.limit - self.used {
            self.exhausted = true;
            return false;
        }
        self.used += n;
        true
    }
}

fn include(target: &mut I, range: I) {
    target.lo = target.lo.min(range.lo);
    target.hi = target.hi.max(range.hi);
}
fn empty() -> I {
    I {
        lo: f64::INFINITY,
        hi: f64::NEG_INFINITY,
    }
}

// The squared radius is rational. Bound individual coefficient ratios,
// which remain tight for a circle with unequal projective weights.
fn squared(x: &Bern2, y: &Bern2, w: &Bern2) -> Result<Option<I>> {
    let p = x.mul(x)?.add(&y.mul(y)?)?;
    let q = w.mul(w)?;
    let mut b = empty();
    for (a, d) in p.0.iter().flatten().zip(q.0.iter().flatten()) {
        if d.lo <= 0. {
            return Ok(None);
        }
        include(&mut b, a.div(*d)?);
    }
    b.lo = b.lo.max(0.);
    Ok(Some(b))
}

#[derive(Clone, Copy)]
struct Cap {
    // z(u,v)=o+u a+v b+uv e on the normalized square.
    o: UV,
    a: UV,
    b: UV,
    e: UV,
    domain: [[f64; 2]; 2],
}
fn det(a: UV, b: UV) -> Result<I> {
    a[0].mul(b[1])?.sub(a[1].mul(b[0])?)
}
fn pair(f: impl Fn(usize) -> Result<I>) -> Result<UV> {
    Ok([f(0)?, f(1)?])
}
fn singular(d: I) -> bool {
    d.lo <= 0. && d.hi >= 0.
}
impl Cap {
    fn new(frame: &Frame, s: &Surface) -> Result<Option<Self>> {
        if (s.degree_u, s.degree_v) != (1, 1)
            || s.weights.iter().flatten().any(|&w| w != s.weights[0][0])
        {
            return Ok(None);
        }
        let p = |i: usize, j: usize| {
            pair(|k| projection(&s.control_points[i][j], frame.origin, frame.rows[k]))
        };
        let (o, u, v, end) = (p(0, 0)?, p(1, 0)?, p(0, 1)?, p(1, 1)?);
        let a = pair(|k| u[k].sub(o[k]))?;
        let b = pair(|k| v[k].sub(o[k]))?;
        let e = pair(|k| end[k].sub(u[k])?.sub(b[k]))?;
        let unit = I::new(0., 1.)?;
        let du = pair(|k| a[k].add(e[k].mul(unit)?))?;
        let dv = pair(|k| b[k].add(e[k].mul(unit)?))?;
        if singular(det(du, dv)?) || singular(det(a, b)?) {
            return Ok(None);
        }
        Ok(Some(Self {
            o,
            a,
            b,
            e,
            domain: [[s.knots_u[1], s.knots_u[2]], [s.knots_v[1], s.knots_v[2]]],
        }))
    }

    // On a regular projected cap the only interior critical value is zero.
    // Enclose all preimages of zero, then use the actual UV loops (including
    // holes) to exclude them. An undecided classification retains zero.
    fn excludes_axis(&self, m: &Model, id: usize, work: &mut Budget) -> Result<bool> {
        let d = det(self.a, self.b)?;
        let unit = I::new(0., 1.)?;
        let rhs = pair(|k| I::point(0.).sub(self.o[k])?.sub(self.e[k].mul(unit)?))?;
        // Opposite cap and hole windings can reverse the projected basis.
        let uv = [
            det(rhs, self.b)?.div_signed(d)?,
            det(self.a, rhs)?.div_signed(d)?,
        ];
        let mut rect = self.domain;
        for (k, t) in uv.into_iter().enumerate() {
            if t.hi < 0. || t.lo > 1. {
                return Ok(true);
            }
            let [lo, hi] = self.domain[k];
            let x = I::point(lo).add(I::point(hi).sub(I::point(lo))?.mul(t)?)?;
            rect[k] = [x.lo.max(lo), x.hi.min(hi)];
            if rect[k][0] > rect[k][1] {
                return Ok(true);
            }
        }
        let n = (work.limit - work.used).min(4096);
        if n == 0 {
            work.exhausted = true;
            return Ok(false);
        }
        let domain = FaceDomain::new(m, id, 1e-10)?;
        let classified = domain.classify(rect, n)?;
        if !work.take(classified.cells) {
            return Ok(false);
        }
        if classified.reason == nurbs_core::trim_domain::ClassificationReason::WorkLimit {
            work.exhausted = true;
        }
        Ok(classified.location == Location::Outside)
    }

    fn boundary(&self, c: &Curve) -> Result<Option<I>> {
        let n = c.degree + 1;
        if c.periodic
            || n > 7
            || c.weights.len() != n
            || c.weights.iter().any(|w| *w <= 0.)
            || !c.knots[..n].iter().all(|x| *x == c.knots[0])
            || !c.knots[n..].iter().all(|x| *x == c.knots[n])
        {
            return Ok(None);
        }
        let w = Bern2(c.weights.iter().map(|w| vec![I::point(*w)]).collect());
        let coord = |k: usize| -> Result<Bern2> {
            let [lo, hi] = self.domain[k];
            let span = I::point(hi).sub(I::point(lo))?;
            let mut out = w.clone();
            for (i, row) in out.0.iter_mut().enumerate() {
                row[0] = row[0].mul(
                    I::point(c.control_points[i][k])
                        .sub(I::point(lo))?
                        .div(span)?,
                )?;
            }
            Ok(out)
        };
        let (u, v) = (coord(0)?, coord(1)?);
        let (ww, uw, vw, uv) = (w.mul(&w)?, u.mul(&w)?, v.mul(&w)?, u.mul(&v)?);
        let map = |k: usize| -> Result<Bern2> {
            let mut r = ww.clone();
            for (i, row) in r.0.iter_mut().enumerate() {
                row[0] = self.o[k]
                    .mul(ww.0[i][0])?
                    .add(self.a[k].mul(uw.0[i][0])?)?
                    .add(self.b[k].mul(vw.0[i][0])?)?
                    .add(self.e[k].mul(uv.0[i][0])?)?;
            }
            Ok(r)
        };
        squared(&map(0)?, &map(1)?, &ww)
    }

    fn extent(&self, m: &Model, id: usize, work: &mut Budget) -> Result<Option<I>> {
        let f = &m.faces[id];
        let mut range = empty();
        for &wire in std::iter::once(&f.outer).chain(&f.holes) {
            let edges = &m.loops[wire].coedges;
            if edges.len() > 256 || !work.take(edges.len()) {
                return Ok(None);
            }
            let mut curves = Vec::new();
            for edge in edges {
                curves.extend(active_coedge_pcurves(&f.surface, edge)?);
            }
            if curves.len() > 256 || exact_loop_joins(&curves)? != Some(true) {
                return Ok(None);
            }
            if !work.take(curves.len().saturating_sub(edges.len())) {
                return Ok(None);
            }
            for c in &curves {
                let Some(r) = self.boundary(c)? else {
                    return Ok(None);
                };
                include(&mut range, r);
            }
        }
        if range.lo > 0. && !self.excludes_axis(m, id, work)? {
            range.lo = 0.;
        }
        Ok(Some(range))
    }
}

impl Frame {
    fn extent(&self, m: &Model, work: &mut Budget) -> Result<Option<I>> {
        let mut r = empty();
        for (id, f) in m.faces.iter().enumerate() {
            if !work.take(1) {
                return Ok(None);
            }
            if let Some(cap) = Cap::new(self, &f.surface)?
                && let Ok(Some(range)) = cap.extent(m, id, work)
            {
                include(&mut r, range);
                continue;
            }
            // The full patch safely encloses all trims when a cap cannot
            // be narrowed, including non-affine maps or non-exact joins.
            let (w, local) = local_coordinates(
                &f.surface,
                self.origin,
                [self.rows[0], self.rows[1], [0.; 3]],
            )?;
            let Some(interval) = squared(&local[0], &local[1], &w)? else {
                return Ok(None);
            };
            include(&mut r, interval);
        }
        if r.lo > r.hi || !r.hi.is_finite() {
            return Ok(None);
        }
        Ok(Some(I {
            lo: r.lo.sqrt().next_down().max(0.),
            hi: r.hi.sqrt().next_up(),
        }))
    }
}

/// Try frames proposed by four-sided hole loops. The gap is checked using
/// every authored face in both models. No circle fit is trusted as evidence.
pub(crate) fn radial_clearance(
    a: &Model,
    b: &Model,
    gap: f64,
    limit: usize,
    shifts: &[[I; 3]],
) -> Result<(f64, usize, bool)> {
    let mut work = Budget {
        used: 0,
        limit,
        exhausted: false,
    };
    let mut best = 0f64;
    if [a, b].iter().any(|m| {
        m.bodies.is_empty()
            || m.shells.iter().any(|s| !s.closed)
            || !super::separation::bezier_supports(m)
    }) {
        return Ok((0., 0, false));
    }
    let mut attempted = 0;
    'candidates: for m in [a, b] {
        for &wire in m.faces.iter().flat_map(|f| &f.holes) {
            if attempted >= 8 || !work.take(1) {
                break 'candidates;
            }
            let Some(frame) = Frame::from_ring(m, wire)? else {
                continue;
            };
            attempted += 1;
            let (Some(x), Some(y)) = (frame.extent(a, &mut work)?, frame.extent(b, &mut work)?)
            else {
                continue;
            };
            // The norm of a projected displacement is convex in the
            // displacement. A maximum over its control hull therefore
            // includes the whole rational sweep. A purely axial motion
            // consumes no radial clearance apart from rounding bounds.
            let mut drift = 0f64;
            if !work.take(shifts.len()) {
                break 'candidates;
            }
            for shift in shifts {
                let q = pair(|i| {
                    let mut sum = I::point(0.);
                    for (v, t) in frame.rows[i].iter().zip(shift) {
                        sum = sum.add(I::point(*v).mul(*t)?)?;
                    }
                    Ok(sum)
                })?;
                drift =
                    drift.max(nurbs_core::interval_eval::box_distance(&q, &[I::point(0.); 2])?.1);
            }
            let d = ((x.lo - y.hi).max(y.lo - x.hi).next_down() - drift).next_down();
            if d > 0. {
                best = best.max((d / frame.norm_bound).next_down());
                if best >= gap {
                    break 'candidates;
                }
            }
        }
    }
    Ok((best, work.used, work.exhausted))
}

pub(crate) fn separated_radially(a: &Model, b: &Model) -> Result<bool> {
    if !a.faces.iter().chain(&b.faces).any(|f| !f.holes.is_empty()) {
        return Ok(false);
    }
    let gap = a.tolerance_mm.max(b.tolerance_mm);
    Ok(radial_clearance(a, b, gap, 32768, &[])?.0 >= gap)
}
