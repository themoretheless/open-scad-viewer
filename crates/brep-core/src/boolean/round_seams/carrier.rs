//! A cylinder or a cone, and the part of it that a rim encloses.
use super::*;
use nurbs_core::surface::Surface;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Points `origin + z axis + (base + slope z) (cos, sin)`.
#[derive(Clone, Copy)]
pub(super) struct Round {
    pub(super) primitive: AnalyticPrimitive,
    origin: V3,
    axes: [V3; 3],
    base: f64,
    slope: f64,
}

/// The nearest angle to `angle` among those a whole number of turns away.
fn beside(angle: f64, to: f64) -> f64 {
    angle - ((angle - to) / TAU).round() * TAU
}

impl Round {
    pub(super) fn new(primitive: &AnalyticPrimitive) -> Option<Self> {
        let (origin, axis, base, slope) = match *primitive {
            AnalyticPrimitive::Cylinder {
                point,
                axis,
                radius,
            } => (point, axis, radius, 0.),
            AnalyticPrimitive::Cone {
                apex,
                axis,
                half_angle,
            } => (apex, axis, 0., half_angle.tan()),
            _ => return None,
        };
        let axis = unit(axis)?;
        let least = (0..3).min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))?;
        let mut lead = [0.; 3];
        lead[least] = 1.;
        let x = unit(sub(lead, scale(axis, dot(lead, axis))))?;
        Some(Self {
            primitive: *primitive,
            origin,
            axes: [x, cross(axis, x), axis],
            base,
            slope,
        })
    }

    fn radius(&self, z: f64) -> f64 {
        self.base + self.slope * z
    }

    /// Angle, height and distance from the axis.
    fn polar(&self, p: V3) -> [f64; 3] {
        let d = sub(p, self.origin);
        let [x, y, z] = self.axes.map(|a| dot(d, a));
        [y.atan2(x), z, x.hypot(y)]
    }

    /// The distance of a point.
    pub(super) fn miss(&self, p: V3) -> f64 {
        let [_, z, r] = self.polar(p);
        (r - self.radius(z)).abs() / self.slope.hypot(1.)
    }

    /// Whether the corners of a surface lie on the carrier.
    pub(super) fn near(&self, surface: &Surface, near: f64) -> bool {
        let net = &surface.control_points;
        let ends = [&net[0], &net[net.len() - 1]];
        (ends.iter().flat_map(|row| [&row[0], &row[row.len() - 1]]))
            .all(|p| self.miss(xyz(p)) <= near)
    }

    /// A range of angles with one more place in it.
    pub(super) fn wider(&self, p: V3, range: Option<[f64; 2]>) -> [f64; 2] {
        let angle = self.polar(p)[0];
        range.map_or([angle; 2], |r| self.both(r, [angle; 2]))
    }

    /// Two ranges together, the second one brought beside the first.
    pub(super) fn both(&self, a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
        let middle = 0.5 * (b[0] + b[1]);
        let by = beside(middle, 0.5 * (a[0] + a[1])) - middle;
        [a[0].min(b[0] + by), a[1].max(b[1] + by)]
    }

    /// The angle of a generator that goes through the three places.
    pub(super) fn generator(&self, at: [V3; 3], near: f64) -> Option<f64> {
        let across = cross(sub(at[1], at[0]), sub(at[2], at[0]));
        let along = norm(sub(at[2], at[0]));
        let [a, b, c] = at.map(|p| self.polar(p));
        let same = |p: [f64; 3]| (beside(p[0], b[0]) - b[0]).abs() * p[2] <= near;
        (along > 0. && norm(across) <= near * along && same(a) && same(c)).then_some(b[0])
    }

    /// Whether two generators are one; the distance is judged at a place.
    pub(super) fn same_line(&self, a: f64, b: f64, at: V3, near: f64) -> bool {
        (beside(a, b) - b).abs() * self.polar(at)[2] <= 8. * near
    }

    /// Whether the normal of a surface on this carrier points away from the axis.
    pub(super) fn miss_side(&self, surface: &Surface) -> Option<bool> {
        let [a, b] = [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ];
        // Off the middle, where a knot is likely.
        let at = |[a, b]: [f64; 2]| a + 0.4375 * (b - a);
        let jet = surface.evaluate(at(a), at(b)).ok()?;
        let (du, dv) = jet.first_derivatives()?;
        let n = unit(cross(du, dv))?;
        let d = sub(xyz(&jet.point), self.origin);
        let radial = unit(sub(d, scale(self.axes[2], dot(d, self.axes[2]))))?;
        let side = dot(n, radial);
        (side.abs() > 1e-3).then_some(side > 0.)
    }

    /// Angles and heights along a curve; the first angle follows the last one before.
    pub(super) fn track(
        &self,
        curve: &Curve,
        back: bool,
        last: Option<f64>,
    ) -> Result<Option<Vec<[f64; 2]>>> {
        let steps = if curve.degree == 1 && curve.control_points.len() == 2 {
            2
        } else {
            16 * curve.control_points.len()
        };
        let [a, b] = curve.domain();
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let k = if back { steps - k } else { k };
            let t = if k == steps {
                b
            } else {
                a + (b - a) * k as f64 / steps as f64
            };
            let [angle, z, r] = self.polar(xyz(&curve.evaluate(t)?.point));
            if r <= 1e-6 {
                return Ok(None);
            }
            let to = out.last().map(|p| p[0]).or(last).unwrap_or(angle);
            let angle = beside(angle, to);
            if (angle - to).abs() > 1. {
                return Ok(None);
            }
            out.push([angle, z]);
        }
        Ok(Some(out))
    }
}

/// A rectangle of angles and heights with parameters from zero to one.
pub(super) struct Sector<'a> {
    round: &'a Round,
    /// From the first to the last parameter; downwards for a normal to the axis.
    angles: [f64; 2],
    heights: [f64; 2],
    spans: usize,
}

impl<'a> Sector<'a> {
    pub(super) fn around(round: &'a Round, outward: bool, loops: &mut [Vec<Step>]) -> Option<Self> {
        let range = |wires: &[Vec<Step>], k: usize, all: bool| {
            let mut out = [f64::INFINITY, f64::NEG_INFINITY];
            for step in wires.iter().flatten() {
                let n = step.track.len() - 1;
                for (i, p) in step.track.iter().enumerate() {
                    if all || i == 0 || i == n {
                        out = [out[0].min(p[k]), out[1].max(p[k])];
                    }
                }
            }
            out
        };
        // The widest rim is the outer one; the others lie within it.
        let wide = |w: &Vec<Step>| {
            let [a, b] = range(std::slice::from_ref(w), 0, true);
            b - a
        };
        let most = (0..loops.len()).max_by(|&i, &j| wide(&loops[i]).total_cmp(&wide(&loops[j])))?;
        let [a, b] = range(&loops[most..=most], 0, true);
        for wire in loops.iter_mut() {
            let [c, d] = range(std::slice::from_ref(wire), 0, true);
            let by = beside(0.5 * (c + d), 0.5 * (a + b)) - 0.5 * (c + d);
            wire.iter_mut()
                .flat_map(|s| &mut s.track)
                .for_each(|p| p[0] += by);
        }
        // A curve that bulges past the corners may go on between the places seen.
        let padded = |k: usize| {
            let (corners, seen) = (range(loops, k, false), range(loops, k, true));
            let more = 0.05 * (seen[1] - seen[0]);
            let small = 1e-9 * (seen[1] - seen[0]);
            let low = if seen[0] < corners[0] - small {
                seen[0] - more
            } else {
                corners[0]
            };
            let high = if seen[1] > corners[1] + small {
                seen[1] + more
            } else {
                corners[1]
            };
            [low, high]
        };
        let (angles, heights) = (padded(0), padded(1));
        let width = angles[1] - angles[0];
        let sound = width > 0. && width < 1.5 * PI && heights[1] > heights[0];
        if !sound || heights.iter().any(|&z| round.radius(z) <= 0.) {
            return None;
        }
        Some(Self {
            round,
            angles: if outward {
                angles
            } else {
                [angles[1], angles[0]]
            },
            heights,
            spans: (width / FRAC_PI_2 - 1e-6).ceil().max(1.) as usize,
        })
    }

    pub(super) fn uv(&self, [angle, z]: [f64; 2]) -> [f64; 2] {
        let [a, b] = self.angles;
        let [low, high] = self.heights;
        let n = self.spans as f64;
        let share = ((angle - a) / (b - a)).clamp(0., 1.);
        let span = (share * n).floor().min(n - 1.);
        // The clock of an arc runs with the tangent of a quarter of its angle.
        let quarter = 0.25 * (b - a) / n;
        let tau = (quarter * (2. * (share * n - span) - 1.)).tan() / quarter.tan();
        let on = |u: f64| {
            // The ends and the middle are met but for rounding.
            let nearest = (2. * u).round() / 2.;
            if (u - nearest).abs() < 1e-13 {
                nearest
            } else {
                u
            }
        };
        [
            ((span + on(0.5 * (tau + 1.))) / n).clamp(0., 1.),
            on(((z - low) / (high - low)).clamp(0., 1.)),
        ]
    }

    pub(super) fn surface(&self) -> Surface {
        let [a, b] = self.angles;
        let half = 0.5 * (b - a) / self.spans as f64;
        let [x, y, axis] = self.round.axes;
        let count = 2 * self.spans + 1;
        let mut control_points = Vec::with_capacity(count);
        let mut weights = Vec::with_capacity(count);
        for i in 0..count {
            let angle = if i + 1 == count {
                b
            } else {
                a + half * i as f64
            };
            let w = if i % 2 == 1 { half.cos() } else { 1. };
            let (s, c) = angle.sin_cos();
            let ray = add(scale(x, c), scale(y, s));
            let row = self.heights.map(|z| {
                let middle = add(self.round.origin, scale(axis, z));
                add(middle, scale(ray, self.round.radius(z) / w))
                    .map(|x| x + 0.)
                    .to_vec()
            });
            control_points.push(row.to_vec());
            weights.push(vec![w; 2]);
        }
        let n = self.spans as f64;
        let inner = (1..self.spans).flat_map(|k| [k as f64 / n; 2]);
        Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: [0.; 3].into_iter().chain(inner).chain([1.; 3]).collect(),
            knots_v: vec![0., 0., 1., 1.],
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        }
    }
}
