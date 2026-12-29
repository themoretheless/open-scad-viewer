//! A cylinder, a cone, a sphere or a torus, and the part of it that a rim encloses.
use super::chart::Chart;
use super::*;
use nurbs_core::surface::Surface;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// What turns around the axis.
#[derive(Clone, Copy)]
enum Side {
    /// At the height `h` the radius is `base + slope h`.
    Line { base: f64, slope: f64 },
    /// An arc of the radius `small` about a place at the distance `big` from the axis;
    /// `h` is the angle on it.
    Arc { big: f64, small: f64 },
}

/// A surface around an axis, with places given by the angle around it and by `h`.
#[derive(Clone, Copy)]
pub(super) struct Round {
    pub(super) primitive: AnalyticPrimitive,
    origin: V3,
    axes: [V3; 3],
    side: Side,
}

/// How close to the axis a pole of a sphere is met.
const POLE: f64 = 1e-6;

/// A number without the rounding errors of its recognition.
fn tidy(x: f64) -> f64 {
    let near = (x * 1e9).round() / 1e9;
    if (x - near).abs() <= 5e-11 {
        near + 0.
    } else {
        x
    }
}

/// The nearest angle to `angle` among those a whole number of turns away.
fn beside(angle: f64, to: f64) -> f64 {
    angle - ((angle - to) / TAU).round() * TAU
}

impl Round {
    pub(super) fn new(primitive: &AnalyticPrimitive, surface: &Surface) -> Option<Self> {
        let line = |base, slope| Side::Line { base, slope };
        let (origin, axis, side) = match *primitive {
            AnalyticPrimitive::Cylinder {
                point,
                axis,
                radius,
            } => (point, axis, line(radius, 0.)),
            AnalyticPrimitive::Cone {
                apex,
                axis,
                half_angle,
            } => (apex, axis, line(0., half_angle.tan())),
            AnalyticPrimitive::Sphere { center, radius } => {
                let side = Side::Arc {
                    big: 0.,
                    small: tidy(radius),
                };
                let axis = chart::middle(surface, center).or_else(|| levels(surface))?;
                (center.map(tidy), axis.map(tidy), side)
            }
            AnalyticPrimitive::Torus {
                center,
                axis,
                major_radius: big,
                minor_radius: small,
            } if big > small => (center, axis, Side::Arc { big, small }),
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
            side,
        })
    }

    /// Radius and height above the origin of a place `h`, or of the corner between two
    /// places of an arc, for the weight of that corner.
    fn profile(&self, h: f64, weight: f64) -> [f64; 2] {
        match self.side {
            Side::Line { base, slope } => [base + slope * h, h],
            Side::Arc { big, small } => {
                let (s, c) = h.sin_cos();
                [big + small * c / weight, small * s / weight]
            }
        }
    }

    /// Angle, place along the side and distance from the axis.
    fn polar(&self, p: V3) -> [f64; 3] {
        let d = sub(p, self.origin);
        let [x, y, z] = self.axes.map(|a| dot(d, a));
        let r = x.hypot(y);
        let h = match self.side {
            Side::Line { .. } => z,
            Side::Arc { big, .. } => z.atan2(r - big),
        };
        [y.atan2(x), h, r]
    }

    /// The distance of a point.
    pub(super) fn miss(&self, p: V3) -> f64 {
        let [_, h, r] = self.polar(p);
        match self.side {
            Side::Line { base, slope } => (r - base - slope * h).abs() / slope.hypot(1.),
            Side::Arc { big, small } => {
                let z = dot(sub(p, self.origin), self.axes[2]);
                ((r - big).hypot(z) - small).abs()
            }
        }
    }

    /// Whether a place is a pole of a sphere.
    pub(super) fn pole(&self, p: V3) -> bool {
        matches!(self.side, Side::Arc { big: 0., .. }) && self.polar(p)[2] <= POLE
    }

    /// Whether a part that reaches so far along the side is too long for one face.
    pub(super) fn long(&self, [a, b]: [f64; 2]) -> bool {
        matches!(self.side, Side::Arc { .. }) && b - a > WIDE
    }

    /// Whether the corners of a surface lie on the carrier.
    pub(super) fn near(&self, surface: &Surface, near: f64) -> bool {
        let net = &surface.control_points;
        let ends = [&net[0], &net[net.len() - 1]];
        (ends.iter().flat_map(|row| [&row[0], &row[row.len() - 1]]))
            .all(|p| self.miss(xyz(p)) <= near)
    }

    /// Ranges of the angle and along the side with one more place in them.
    pub(super) fn wider(&self, p: V3, range: Option<Reach>) -> Reach {
        let [angle, h, _] = self.polar(p);
        match range {
            // Every angle meets a pole.
            Some(r) if self.pole(p) => self.both(r, [r[0], [h; 2]]),
            Some(r) => self.both(r, [[angle; 2], [h; 2]]),
            None => [[angle; 2], [h; 2]],
        }
    }

    /// Two ranges together, the second one brought beside the first.
    pub(super) fn both(&self, a: Reach, b: Reach) -> Reach {
        let round = [true, matches!(self.side, Side::Arc { .. })];
        [0, 1].map(|k| {
            let ([a0, a1], [b0, b1]) = (a[k], b[k]);
            let middle = 0.5 * (b0 + b1);
            let by = if round[k] {
                beside(middle, 0.5 * (a0 + a1)) - middle
            } else {
                0.
            };
            [a0.min(b0 + by), a1.max(b1 + by)]
        })
    }

    /// The angle of a generator that goes through the three places.
    pub(super) fn generator(&self, at: [V3; 3], near: f64) -> Option<f64> {
        if matches!(self.side, Side::Arc { .. }) {
            let [a, b, c] = at.map(|p| self.polar(p));
            let same = |p: [f64; 3]| (beside(p[0], b[0]) - b[0]).abs() * p[2] <= near;
            let moves = (beside(a[1], b[1]) - b[1]).abs() > 1e-6;
            return (b[2] > POLE && moves && same(a) && same(c)).then_some(b[0]);
        }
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
        let flat = sub(d, scale(self.axes[2], dot(d, self.axes[2])));
        let out = match self.side {
            Side::Line { .. } => unit(flat)?,
            Side::Arc { big: 0., .. } => unit(d)?,
            Side::Arc { big, .. } => unit(sub(d, scale(unit(flat)?, big)))?,
        };
        let side = dot(n, out);
        (side.abs() > 1e-3).then_some(side > 0.)
    }

    /// Angles and places along the side of a curve; the first ones follow the last ones
    /// before. At a pole the angle is that of the curve beside it.
    pub(super) fn track(
        &self,
        curve: &Curve,
        back: bool,
        last: Option<[f64; 2]>,
    ) -> Result<Option<Vec<[f64; 2]>>> {
        let steps = if curve.degree == 1 && curve.control_points.len() == 2 {
            2
        } else {
            16 * curve.control_points.len()
        };
        let [a, b] = curve.domain();
        let bent = matches!(self.side, Side::Arc { .. });
        let mut seen = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let k = if back { steps - k } else { k };
            let t = if k == steps {
                b
            } else {
                a + (b - a) * k as f64 / steps as f64
            };
            seen.push(xyz(&curve.evaluate(t)?.point));
        }
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(steps + 1);
        for (k, &p) in seen.iter().enumerate() {
            let [mut angle, mut h, r] = self.polar(p);
            let pole = self.pole(p);
            if pole && (k == 0 || k == steps) {
                angle = self.polar(seen[if k == 0 { 1 } else { steps - 1 }])[0];
                h = FRAC_PI_2.copysign(h);
            } else if r <= POLE {
                return Ok(None);
            }
            let to = out.last().copied().or(last).unwrap_or([angle, h]);
            angle = beside(angle, to[0]);
            if bent {
                h = beside(h, to[1]);
            }
            // The rim may turn at a pole.
            let turns = pole && k == 0;
            if (angle - to[0]).abs() > 1. && !turns || bent && (h - to[1]).abs() > 1. {
                return Ok(None);
            }
            out.push([angle, h]);
        }
        Ok(Some(out))
    }
}

/// Ranges of the angle around the axis and of the place along the side.
pub(super) type Reach = [[f64; 2]; 2];

/// The axis of a patch of a sphere: rows of its net lie in planes across the axis.
fn levels(surface: &Surface) -> Option<V3> {
    let net = &surface.control_points;
    let across = |row: &[V3]| -> Option<V3> {
        let far = |a: V3, b: V3| norm(sub(a, b));
        let (first, last) = (row[0], row[row.len() - 1]);
        let middle = row[row.len() / 2];
        if row.len() < 3 || far(first, last) <= POLE {
            return None;
        }
        unit(cross(sub(middle, first), sub(last, first)))
    };
    let of = |rows: Vec<Vec<V3>>| -> Option<V3> {
        let found: Vec<V3> = rows.iter().filter_map(|row| across(row)).collect();
        let axis = *found.first()?;
        (found.len() > 1 && found.iter().all(|n| norm(cross(*n, axis)) < 1e-9)).then_some(axis)
    };
    let rows = net.iter().map(|r| r.iter().map(|p| xyz(p)).collect());
    let columns = (0..net[0].len()).map(|j| net.iter().map(|r| xyz(&r[j])).collect());
    of(rows.collect()).or_else(|| of(columns.collect()))
}

/// Spans of a quarter at most.
fn quarters(width: f64) -> usize {
    (width / FRAC_PI_2 - 1e-6).ceil().max(1.) as usize
}

/// The parameter from zero to one of an angle between two ends, on so many arcs.
fn clock(angle: f64, [a, b]: [f64; 2], spans: usize) -> f64 {
    let n = spans as f64;
    let share = ((angle - a) / (b - a)).clamp(0., 1.);
    let span = (share * n).floor().min(n - 1.);
    // The clock of an arc runs with the tangent of a quarter of its angle.
    let quarter = 0.25 * (b - a) / n;
    let tau = (quarter * (2. * (share * n - span) - 1.)).tan() / quarter.tan();
    ((span + rounded(0.5 * (tau + 1.))) / n).clamp(0., 1.)
}

/// The ends and the middle are met but for rounding.
fn rounded(u: f64) -> f64 {
    let nearest = (2. * u).round() / 2.;
    if (u - nearest).abs() < 1e-13 {
        nearest
    } else {
        u
    }
}

/// Angles of the poles of so many arcs, with the weights of the corners.
fn corners([a, b]: [f64; 2], spans: usize) -> Vec<[f64; 2]> {
    let half = 0.5 * (b - a) / spans as f64;
    (0..=2 * spans)
        .map(|i| {
            let at = if i == 2 * spans {
                b
            } else {
                a + half * i as f64
            };
            [at, if i % 2 == 1 { half.cos() } else { 1. }]
        })
        .collect()
}

fn knots(spans: usize) -> Vec<f64> {
    let inner = (1..spans).flat_map(|k| [k as f64 / spans as f64; 2]);
    [0.; 3].into_iter().chain(inner).chain([1.; 3]).collect()
}

impl Round {
    /// The chart for loops on a sphere; none on another carrier.
    pub(super) fn chart(
        &self,
        outward: bool,
        loops: &[Vec<Step>],
        near: f64,
    ) -> Option<Option<Chart>> {
        match self.side {
            Side::Arc { big: 0., small } => {
                let around = Chart::around(self.origin, small, self.axes, outward, loops, near);
                Some(around)
            }
            _ => None,
        }
    }
}

/// A rectangle of angles and heights with parameters from zero to one.
pub(super) struct Sector<'a> {
    round: &'a Round,
    /// From the first to the last parameter; downwards for a normal to the axis.
    angles: [f64; 2],
    heights: [f64; 2],
    /// Arcs around and along the side; none along a straight one.
    spans: [usize; 2],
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
        let bent = matches!(round.side, Side::Arc { .. });
        let most = (0..loops.len()).max_by(|&i, &j| wide(&loops[i]).total_cmp(&wide(&loops[j])))?;
        for k in 0..if bent { 2 } else { 1 } {
            let [a, b] = range(&loops[most..=most], k, true);
            for wire in loops.iter_mut() {
                let [c, d] = range(std::slice::from_ref(wire), k, true);
                let by = beside(0.5 * (c + d), 0.5 * (a + b)) - 0.5 * (c + d);
                wire.iter_mut()
                    .flat_map(|s| &mut s.track)
                    .for_each(|p| p[k] += by);
            }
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
        let (width, height) = (angles[1] - angles[0], heights[1] - heights[0]);
        let sound = width > 0. && width < 1.5 * PI && height > 0.;
        let small = |&h: &f64| !bent && round.profile(h, 1.)[0] <= 0.;
        if !sound || bent && height > 1.5 * PI || heights.iter().any(small) {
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
            spans: [quarters(width), if bent { quarters(height) } else { 0 }],
        })
    }

    pub(super) fn uv(&self, [angle, h]: [f64; 2]) -> [f64; 2] {
        let [low, high] = self.heights;
        let along = match self.spans[1] {
            0 => rounded(((h - low) / (high - low)).clamp(0., 1.)),
            n => clock(h, self.heights, n),
        };
        [clock(angle, self.angles, self.spans[0]), along]
    }

    pub(super) fn surface(&self) -> Surface {
        let [x, y, axis] = self.round.axes;
        let across = match self.spans[1] {
            0 => self.heights.map(|h| [h, 1.]).to_vec(),
            n => corners(self.heights, n),
        };
        let mut control_points = Vec::new();
        let mut weights = Vec::new();
        for [angle, w] in corners(self.angles, self.spans[0]) {
            let (s, c) = angle.sin_cos();
            let ray = add(scale(x, c), scale(y, s));
            let pole = |&[h, v]: &[f64; 2]| {
                let [r, z] = self.round.profile(h, v);
                let middle = add(self.round.origin, scale(axis, z));
                add(middle, scale(ray, r / w)).map(|x| x + 0.).to_vec()
            };
            control_points.push(across.iter().map(pole).collect());
            weights.push(across.iter().map(|[_, v]| w * v).collect());
        }
        let (degree_v, knots_v) = match self.spans[1] {
            0 => (1, vec![0., 0., 1., 1.]),
            n => (2, knots(n)),
        };
        Surface {
            degree_u: 2,
            degree_v,
            knots_u: knots(self.spans[0]),
            knots_v,
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        }
    }
}
