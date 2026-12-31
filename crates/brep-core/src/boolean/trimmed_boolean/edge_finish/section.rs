//! The section across an edge: two walls, lines or circles, that meet in a corner, and
//! the line or arc that replaces the corner.
use super::{Finish, refused};
use crate::Result;
use crate::boolean::trimmed_boolean::patches::Uv;
use crate::boolean::trimmed_boolean::symmetry::Flat;
use nurbs_core::curve::Curve;

fn minus(a: Uv, b: Uv) -> Uv {
    [a[0] - b[0], a[1] - b[1]]
}
fn plus(a: Uv, b: Uv, s: f64) -> Uv {
    [a[0] + s * b[0], a[1] + s * b[1]]
}
fn dot(a: Uv, b: Uv) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn turn(a: Uv, b: Uv) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn length(a: Uv) -> f64 {
    a[0].hypot(a[1])
}

/// A wall of the section with its directions at the corner.
#[derive(Clone, Copy, Debug)]
pub(in crate::boolean::trimmed_boolean) struct Wall {
    flat: Flat,
    /// Out of the material.
    outward: Uv,
    /// Along the wall, away from the corner.
    into: Uv,
}

impl Flat {
    /// The line or circle of a profile that passes through a corner with a normal.
    pub(in crate::boolean::trimmed_boolean) fn wall(
        profile: &[Self],
        at: Uv,
        outward: Uv,
        into: Uv,
        near: f64,
    ) -> Option<Wall> {
        let flat = *(profile.iter()).find(|f| match **f {
            Self::Line(n, d) => (dot(n, at) - d).abs() <= near && turn(n, outward).abs() < 1e-4,
            Self::Circle(c, r) => {
                let v = minus(at, c);
                (length(v) - r).abs() <= near && turn(v, outward).abs() < 1e-4 * r
            }
        })?;
        Some(Wall {
            flat,
            outward,
            into,
        })
    }
}

impl Wall {
    /// The curve of the centers of circles of a radius that touch the wall, on the
    /// outer side for a positive radius.
    fn shifted(&self, by: f64, at: Uv) -> Option<Flat> {
        match self.flat {
            Flat::Line(n, d) => Some(Flat::Line(n, d + by * dot(n, self.outward).signum())),
            Flat::Circle(c, r) => {
                let r = r + by * dot(minus(at, c), self.outward).signum();
                (r > 0.).then_some(Flat::Circle(c, r))
            }
        }
    }

    /// The nearest point of the wall.
    fn under(&self, p: Uv) -> Uv {
        match self.flat {
            Flat::Line(n, d) => plus(p, n, d - dot(n, p)),
            Flat::Circle(c, r) => {
                let v = minus(p, c);
                plus(c, v, r / length(v).max(f64::MIN_POSITIVE))
            }
        }
    }

    /// The point of the wall at a distance from the corner.
    fn away(&self, at: Uv, far: f64) -> Option<Uv> {
        match self.flat {
            Flat::Line(..) => Some(plus(at, self.into, far)),
            Flat::Circle(c, r) => {
                let half = far / (2. * r);
                (half < 1.).then(|| {
                    let v = minus(at, c);
                    let angle = 2. * half.asin() * turn(v, self.into).signum();
                    let (s, k) = angle.sin_cos();
                    [c[0] + k * v[0] - s * v[1], c[1] + s * v[0] + k * v[1]]
                })
            }
        }
    }

    fn curves(&self, from: Uv, to: Uv) -> Vec<Curve> {
        match self.flat {
            Flat::Line(..) => vec![line(from, to)],
            Flat::Circle(c, _) => arc(c, from, to),
        }
    }
}

/// The part of a disk between two directions from its center.
pub(super) fn sector(radius: f64, angle: f64) -> Vec<Curve> {
    let (s, c) = angle.sin_cos();
    let (a, b) = ([radius, 0.], [radius * c, radius * s]);
    let mut out = vec![line([0.; 2], a)];
    out.extend(arc([0.; 2], a, b));
    out.push(line(b, [0.; 2]));
    out
}

pub(super) fn line(a: Uv, b: Uv) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// The shorter arc between two points of a circle, in pieces of a third at most.
pub(super) fn arc(center: Uv, from: Uv, to: Uv) -> Vec<Curve> {
    let (u, v) = (minus(from, center), minus(to, center));
    let angle = turn(u, v).atan2(dot(u, v));
    let n = if angle.abs() > std::f64::consts::TAU / 3. + 1e-9 {
        2
    } else {
        1
    };
    let step = angle / f64::from(n);
    let at = |k: i32| -> Uv {
        if k == 0 {
            return from;
        }
        if k == n {
            return to;
        }
        let (s, c) = (step * f64::from(k)).sin_cos();
        [
            center[0] + c * u[0] - s * u[1],
            center[1] + s * u[0] + c * u[1],
        ]
    };
    let weight = (0.5 * step).cos();
    (0..n)
        .map(|k| {
            let (a, b) = (at(k), at(k + 1));
            let middle = minus(plus(a, b, 1.), [2. * center[0], 2. * center[1]]);
            let tip = plus(center, middle, 0.5 / (weight * weight));
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![a.to_vec(), tip.to_vec(), b.to_vec()],
                weights: vec![1., weight, 1.],
                periodic: false,
            }
        })
        .collect()
}

/// Common points of two curves of centers.
fn common(a: Flat, b: Flat) -> Vec<Uv> {
    match (a, b) {
        (Flat::Line(n, d), Flat::Line(m, e)) => {
            let det = turn(n, m);
            if det == 0. {
                return Vec::new();
            }
            vec![[(d * m[1] - e * n[1]) / det, (n[0] * e - m[0] * d) / det]]
        }
        (Flat::Line(n, d), Flat::Circle(c, r)) | (Flat::Circle(c, r), Flat::Line(n, d)) => {
            let foot = plus(c, n, d - dot(n, c));
            let square = r * r - (d - dot(n, c)).powi(2);
            if square < 0. {
                return Vec::new();
            }
            [1., -1.]
                .map(|s| plus(foot, [-n[1], n[0]], s * square.sqrt()))
                .to_vec()
        }
        (Flat::Circle(c, r), Flat::Circle(e, s)) => {
            let v = minus(e, c);
            let far = length(v);
            if far == 0. {
                return Vec::new();
            }
            let n = [v[0] / far, v[1] / far];
            let d = (far * far + r * r - s * s) / (2. * far);
            common(Flat::Line(n, dot(n, c) + d), Flat::Circle(c, r))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Corner {
    pub(super) at: Uv,
    walls: [Wall; 2],
    /// Material fills more than half of the section.
    pub(super) inner: bool,
}

/// What replaces a corner: where it leaves both walls, and the center of an arc.
pub(super) struct Cut {
    pub(super) contacts: [Uv; 2],
    pub(super) center: Option<Uv>,
}

impl Cut {
    /// Rounding beside the axis of an arc is on the axis.
    pub(super) fn settle(&mut self, near: f64) {
        for p in self.contacts.iter_mut().chain(&mut self.center) {
            if p[0].abs() <= near {
                p[0] = 0.;
            }
        }
    }
}

impl Corner {
    /// How far from the edge its new face starts.
    pub(super) fn size(&self, cut: &Cut) -> f64 {
        (cut.contacts.iter())
            .map(|p| length(minus(*p, self.at)))
            .fold(0., f64::max)
    }

    /// Whether both walls are straight across the edge, so that the section may grow.
    pub(super) fn straight(&self) -> bool {
        (self.walls.iter()).all(|w| matches!(w.flat, Flat::Line(..)))
    }

    pub(super) fn on_wall(&self, p: Uv, near: f64) -> bool {
        (self.walls.iter()).any(|w| length(minus(p, w.under(p))) <= near)
    }

    /// Which wall a point lies on between the corner and the new face, and at what part
    /// of the way.
    pub(super) fn beside(&self, cut: &Cut, p: Uv, near: f64) -> Option<(usize, f64)> {
        let far = length(minus(p, self.at));
        (0..2).find_map(|i| {
            let w = &self.walls[i];
            let size = length(minus(cut.contacts[i], self.at));
            (length(minus(p, w.under(p))) <= near
                && dot(minus(p, self.at), w.into) > near
                && far > near
                && far < size - near)
                .then_some((i, far / size))
        })
    }

    /// None when the walls are smooth there.
    pub(super) fn new(at: Uv, mut walls: [Wall; 2]) -> Option<Self> {
        // A wall that misses the corner by rounding would cross the arc next to its end.
        for wall in &mut walls {
            if let Flat::Line(n, d) = &mut wall.flat {
                *d = dot(*n, at);
            }
        }
        let rise = dot(walls[0].into, walls[1].outward);
        (rise.abs() > 1e-3).then_some(Self {
            at,
            walls,
            inner: rise > 0.,
        })
    }

    pub(super) fn cut(&self, finish: Finish, near: f64) -> Result<Cut> {
        let big = || refused("The size is too large for the walls beside the edge");
        let (contacts, center) = match finish {
            Finish::Bevel { distance_mm } => {
                let [a, b] = self.walls.map(|w| w.away(self.at, distance_mm));
                ([a.ok_or_else(big)?, b.ok_or_else(big)?], None)
            }
            // Of a radius that changes: the largest section.
            Finish::Round { .. } | Finish::Taper { .. } | Finish::Smooth { .. } => {
                let size = finish.sizes()[1];
                let by = if self.inner { size } else { -size };
                let [a, b] = self.walls.map(|w| w.shifted(by, self.at));
                let far = |p: &Uv| length(minus(*p, self.at));
                let center = (common(a.ok_or_else(big)?, b.ok_or_else(big)?).into_iter())
                    .min_by(|p, q| far(p).total_cmp(&far(q)))
                    .ok_or_else(big)?;
                (self.walls.map(|w| w.under(center)), Some(center))
            }
        };
        for (p, w) in contacts.iter().zip(&self.walls) {
            if dot(minus(*p, self.at), w.into) <= near {
                return Err(big());
            }
        }
        Ok(Cut { contacts, center })
    }
}

/// A rectangle around a corner and its new face.
pub(super) fn around(corner: &Corner, cut: &Cut, wire: &[Curve]) -> Result<[Uv; 2]> {
    let (mut low, mut high) = (corner.at, corner.at);
    for c in wire {
        let [a, b] = c.domain();
        for i in 0..=8 {
            let p = c.evaluate(a + (b - a) * f64::from(i) / 8.)?.point;
            for k in 0..2 {
                (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
            }
        }
    }
    let more = 0.1 * corner.size(cut);
    Ok([low.map(|x| x - more), high.map(|x| x + more)])
}

/// The boundary of a rectangle, with its inside on the left.
pub(super) fn rectangle([low, high]: [Uv; 2]) -> Vec<Curve> {
    let ring = [low, [high[0], low[1]], high, [low[0], high[1]]];
    (0..4).map(|i| line(ring[i], ring[(i + 1) % 4])).collect()
}

/// The boundary of the corner that goes away, with its inside on the left.
pub(super) fn outline(corner: &Corner, cut: &Cut) -> Result<Vec<Curve>> {
    let [mut a, mut b] = cut.contacts;
    let mut walls = corner.walls;
    if turn(minus(a, corner.at), minus(b, corner.at)) < 0. {
        (a, b) = (b, a);
        walls.reverse();
    }
    let mut out = walls[0].curves(corner.at, a);
    out.extend(
        cut.center
            .map_or_else(|| vec![line(a, b)], |c| arc(c, a, b)),
    );
    out.extend(walls[1].curves(b, corner.at));
    Ok(out)
}
