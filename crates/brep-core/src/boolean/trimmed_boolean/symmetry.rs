//! Two figures with one axis, or both straight along one direction, meet where their
//! profiles in a plane meet. Lines and circles tell exactly whether they cross, touch
//! or stay apart; dividing the faces would never end along a line of contact.
use super::contacts::{contacts, nearest};
use super::nodes::{Contacts, around, boundary, plane_at};
use super::patches::Uv;
use super::*;
use crate::intersections::sphere_sphere::circle_curve;
use nurbs_core::analysis::analytic_recognition::AnalyticPrimitive as Figure;

#[derive(Clone, Copy, Debug)]
pub(super) enum Flat {
    /// `n . p = d`
    Line(Uv, f64),
    Circle(Uv, f64),
}

/// A plane through the axis with signed distances from it, or a plane across a
/// direction.
pub(super) struct Frame {
    pub(super) origin: V3,
    pub(super) axis: V3,
    pub(super) across: [V3; 2],
    pub(super) turned: bool,
}

#[derive(Debug, PartialEq)]
enum Meeting {
    Apart,
    Touch(Uv),
    Cross,
}

pub(super) fn frame(origin: V3, axis: V3, turned: bool) -> Option<Frame> {
    let axis = unit(axis)?;
    let k = (0..3).min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))?;
    let mut side = [0.; 3];
    side[k] = 1.;
    let first = unit(cross(axis, side))?;
    Some(Frame {
        origin,
        axis,
        across: [first, cross(axis, first)],
        turned,
    })
}

/// The frames that a pair may have in common.
fn frames(a: &Figure, b: &Figure) -> Vec<Frame> {
    let axis = |f: &Figure| match *f {
        Figure::Cylinder { point, axis, .. } => Some((point, axis)),
        Figure::Cone { apex, axis, .. } => Some((apex, axis)),
        Figure::Torus { center, axis, .. } => Some((center, axis)),
        Figure::Plane { .. } | Figure::Sphere { .. } => None,
    };
    let mut out = Vec::new();
    match (axis(a).or_else(|| axis(b)), a, b) {
        (Some((o, d)), _, _) => out.push(frame(o, d, true)),
        (None, Figure::Sphere { center, .. }, Figure::Plane { normal, .. })
        | (None, Figure::Plane { normal, .. }, Figure::Sphere { center, .. }) => {
            out.push(frame(*center, *normal, true));
        }
        (None, Figure::Sphere { center: p, .. }, Figure::Sphere { center: q, .. }) => {
            out.push(frame(*p, sub(*q, *p), true));
        }
        _ => {}
    }
    if let Some((o, d)) = [a, b].into_iter().find_map(|f| match *f {
        Figure::Cylinder { point, axis, .. } => Some((point, axis)),
        _ => None,
    }) {
        out.push(frame(o, d, false));
    }
    out.into_iter().flatten().collect()
}

impl Frame {
    /// The profile of a figure, if it has the symmetry of the frame.
    pub(super) fn profile(&self, figure: &Figure, size: f64, near: f64) -> Option<Vec<Flat>> {
        let along = |d: V3| norm(cross(self.axis, d)) * size <= near;
        let height = |p: V3| dot(sub(p, self.origin), self.axis);
        let on_axis = |p: V3| {
            let v = sub(p, self.origin);
            norm(sub(v, scale(self.axis, height(p)))) <= near
        };
        let both =
            |x: f64, y: f64, r: f64| Some(vec![Flat::Circle([x, y], r), Flat::Circle([-x, y], r)]);
        match *figure {
            Figure::Plane { normal, offset } => {
                let d = -offset - dot(normal, self.origin);
                if self.turned {
                    (along(normal))
                        .then(|| vec![Flat::Line([0., 1.], d * dot(normal, self.axis).signum())])
                } else {
                    let n = self.across.map(|x| dot(x, normal));
                    let level = dot(normal, self.axis).abs() * size <= near;
                    let length = n[0].hypot(n[1]);
                    level.then(|| vec![Flat::Line(n.map(|x| x / length), d / length)])
                }
            }
            Figure::Sphere { center, radius } => (self.turned && on_axis(center))
                .then(|| vec![Flat::Circle([0., height(center)], radius)]),
            Figure::Cylinder {
                point,
                axis,
                radius,
            } => {
                if !along(axis) {
                    None
                } else if !self.turned {
                    let v = sub(point, self.origin);
                    let c = self.across.map(|x| dot(x, v));
                    Some(vec![Flat::Circle(c, radius)])
                } else {
                    on_axis(point).then(|| [1., -1.].map(|s| Flat::Line([s, 0.], radius)).to_vec())
                }
            }
            Figure::Cone {
                apex,
                axis,
                half_angle,
            } => (self.turned && along(axis) && on_axis(apex)).then(|| {
                let (s, c) = half_angle.sin_cos();
                let h = height(apex);
                [1., -1.].map(|k| Flat::Line([k * c, -s], -s * h)).to_vec()
            }),
            Figure::Torus {
                center,
                axis,
                major_radius,
                minor_radius,
            } => (self.turned && along(axis) && on_axis(center))
                .then(|| both(major_radius, height(center), minor_radius))
                .flatten(),
        }
    }

    /// All points of the figures over one point of the plane, as far as a box reaches.
    fn locus(&self, [x, y]: Uv, [low, high]: [V3; 2]) -> Curve {
        if self.turned {
            let center = add(self.origin, scale(self.axis, y));
            return circle_curve(center, x.abs(), self.across[0], self.across[1]);
        }
        let foot = add(
            add(self.origin, scale(self.across[0], x)),
            scale(self.across[1], y),
        );
        let middle: V3 = std::array::from_fn(|k| low[k].midpoint(high[k]));
        let reach = 0.5 * dist(low, high);
        let at = dot(sub(middle, foot), self.axis);
        let ends = [at - reach, at + reach].map(|t| add(foot, scale(self.axis, t)).to_vec());
        Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: ends.to_vec(),
            weights: vec![1.; 2],
            periodic: false,
        }
    }
}

fn meet(a: Flat, b: Flat, near: f64) -> Meeting {
    let told = |gap: f64, at: Uv| {
        if gap > near {
            Meeting::Apart
        } else if gap >= -near {
            Meeting::Touch(at)
        } else {
            Meeting::Cross
        }
    };
    match (a, b) {
        (Flat::Line(n, d), Flat::Line(m, e)) => {
            let turn = n[0] * m[0] + n[1] * m[1];
            let level = (n[0] * m[1] - n[1] * m[0]).abs() <= 1e-12;
            if level && (d - turn.signum() * e).abs() > near {
                Meeting::Apart
            } else {
                Meeting::Cross
            }
        }
        (Flat::Line(n, d), Flat::Circle(c, r)) | (Flat::Circle(c, r), Flat::Line(n, d)) => {
            let off = n[0] * c[0] + n[1] * c[1] - d;
            told(off.abs() - r, [c[0] - off * n[0], c[1] - off * n[1]])
        }
        (Flat::Circle(c, r), Flat::Circle(e, s)) => {
            let v = [e[0] - c[0], e[1] - c[1]];
            let d = v[0].hypot(v[1]);
            if d <= near {
                return if (r - s).abs() > near {
                    Meeting::Apart
                } else {
                    Meeting::Cross
                };
            }
            let at = |k: f64| [c[0] + v[0] / d * k, c[1] + v[1] / d * k];
            if d >= r.max(s) {
                told(d - r - s, at(r))
            } else if r >= s {
                told(r - s - d, at(r))
            } else {
                told(s - r - d, at(-r))
            }
        }
    }
}

impl Work<'_> {
    /// The figure of a face, planes included.
    fn primitive(&self, side: usize, face: usize) -> Result<Option<Figure>> {
        let site = &self.sites[side][face];
        if site.carrier.is_plane() {
            let (p, normal) = plane_at(site)?;
            return Ok(Some(Figure::Plane {
                normal,
                offset: -dot(normal, p),
            }));
        }
        Ok(self.figure(side, face)?.map(|f| f.primitive()))
    }

    /// Whether two faces are known to have no section: their figures stay apart, or
    /// touch only along edges that are known already.
    pub(super) fn settled(
        &self,
        contacts: &Contacts,
        faces: [usize; 2],
        guard: &mut BudgetGuard,
    ) -> Result<bool> {
        let (Some(a), Some(b)) = (self.primitive(0, faces[0])?, self.primitive(1, faces[1])?)
        else {
            return Ok(false);
        };
        let sites = [&self.sites[0][faces[0]], &self.sites[1][faces[1]]];
        let size = sites[0].size().max(sites[1].size());
        let near = 8. * self.snap;
        for frame in frames(&a, &b) {
            let (Some(p), Some(q)) = (frame.profile(&a, size, near), frame.profile(&b, size, near))
            else {
                continue;
            };
            let mut touches = Vec::new();
            for &x in &p {
                for &y in &q {
                    match meet(x, y, near) {
                        Meeting::Apart => {}
                        Meeting::Touch(at) => touches.push(at),
                        Meeting::Cross => return Ok(false),
                    }
                }
            }
            for at in touches {
                if frame.turned && at[0].abs() <= self.near {
                    let p = add(frame.origin, scale(frame.axis, at[1]));
                    if (contacts.nodes.iter()).any(|n| dist(n.point, p) <= self.near) {
                        continue;
                    }
                    // Another single point: the search tells whether it matters.
                    return Ok(false);
                }
                let reach = around(sites.iter().flat_map(|s| [&s.low, &s.high]));
                if !self.known_there(contacts, faces, &frame.locus(at, reach), guard)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether every stretch of a line of contact that belongs to both faces is an edge
    /// of one of them.
    fn known_there(
        &self,
        contacts_of: &Contacts,
        faces: [usize; 2],
        line: &Curve,
        guard: &mut BudgetGuard,
    ) -> Result<bool> {
        let common = self.common(contacts_of, faces);
        let mut marks = line.domain().to_vec();
        for side in 0..2 {
            for c in boundary(self.models[side], faces[side]) {
                let edge = &self.models[side].edges[c.edge];
                if edge.degenerate {
                    continue;
                }
                let Ok(met) = contacts(line, &edge.curve, self.near, guard) else {
                    return Ok(false);
                };
                marks.extend(met.iter().map(|x| x[0]));
            }
        }
        marks.sort_by(f64::total_cmp);
        'stretches: for w in marks.windows(2) {
            let p = piece_of(line, w[0].midpoint(w[1]))?;
            if dist(piece_of(line, w[0])?, p) <= self.near {
                continue;
            }
            for curve in &common {
                if nearest(curve, p)?.1 <= self.near {
                    continue 'stretches;
                }
            }
            let mut both = true;
            for side in 0..2 {
                let site = &self.sites[side][faces[side]];
                let foot = if site.meets(p, p, self.near) {
                    site.carrier.foot(p, [0.; 3], site.near(p)?).ok()
                } else {
                    None
                };
                both &= match foot {
                    Some([uv, _]) if dist(site.carrier.point(uv)?, p) <= self.near => {
                        site.holds(uv)? != Some(false)
                    }
                    _ => false,
                };
            }
            if both {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: V3 = [0., 0., 1.];

    fn told(a: Figure, b: Figure) -> Option<Vec<Meeting>> {
        frames(&a, &b).iter().find_map(|f| {
            let (p, q) = (f.profile(&a, 10., 1e-9)?, f.profile(&b, 10., 1e-9)?);
            let all = p
                .iter()
                .flat_map(|&x| q.iter().map(move |&y| meet(x, y, 1e-9)));
            Some(all.collect())
        })
    }

    #[test]
    fn a_rounding_touches_the_plane_and_the_wall_and_crosses_neither() {
        let ring = Figure::Torus {
            center: [1., 2., 4.],
            axis: UP,
            major_radius: 6.,
            minor_radius: 1.,
        };
        let plane = |z: f64| Figure::Plane {
            normal: [0., 0., -1.],
            offset: z,
        };
        let wall = |radius: f64| Figure::Cylinder {
            point: [1., 2., -7.],
            axis: UP,
            radius,
        };
        let touches = |all: Option<Vec<Meeting>>| {
            let all = all.unwrap();
            assert!(!all.contains(&Meeting::Cross));
            all.iter()
                .filter(|m| matches!(m, Meeting::Touch(_)))
                .count()
        };
        assert_eq!(touches(told(ring, plane(5.))), 2);
        assert_eq!(touches(told(ring, plane(5.1))), 0);
        assert_eq!(touches(told(ring, wall(5.))), 2);
        assert_eq!(touches(told(wall(7.), ring)), 2);
        assert_eq!(touches(told(ring, wall(4.9))), 0);
        assert!(told(ring, plane(4.9)).unwrap().contains(&Meeting::Cross));
        assert!(told(ring, wall(5.1)).unwrap().contains(&Meeting::Cross));
    }

    #[test]
    fn a_cone_meets_the_cylinder_on_its_axis_at_the_right_height() {
        let cone = Figure::Cone {
            apex: [0., 0., 1.],
            axis: UP,
            half_angle: 0.5f64.atan(),
        };
        let f = frames(&cone, &cone).remove(0);
        for flat in f.profile(&cone, 10., 1e-9).unwrap() {
            let Flat::Line(n, d) = flat else {
                panic!("{flat:?}")
            };
            // Radius 2 at 4 above the apex, on one of the two lines; the origin of the
            // frame is the apex.
            let on = |x: f64, y: f64| (n[0] * x + n[1] * y - d).abs() < 1e-12;
            assert!(on(0., 0.) && (on(2., 4.) || on(-2., 4.)));
        }
    }

    #[test]
    fn cylinders_side_by_side_touch_along_a_line() {
        let rod = |x: f64, radius: f64| Figure::Cylinder {
            point: [x, 0., 3.],
            axis: UP,
            radius,
        };
        let one = |a, b| {
            let mut all = told(a, b).unwrap();
            assert_eq!(all.len(), 1);
            all.remove(0)
        };
        assert!(matches!(one(rod(0., 2.), rod(5., 3.)), Meeting::Touch(_)));
        assert!(matches!(one(rod(0., 5.), rod(2., 3.)), Meeting::Touch(_)));
        assert!(matches!(one(rod(0., 3.), rod(2., 5.)), Meeting::Touch(_)));
        assert_eq!(one(rod(0., 2.), rod(4.9, 3.)), Meeting::Cross);
        assert_eq!(one(rod(0., 2.), rod(5.1, 3.)), Meeting::Apart);
    }
}
