//! The place of a ball that touches both faces beside an edge, or of a bevel.
use super::spine::Spine;
use super::*;
use crate::features::direct_edit::replace::reproject::stretch;

/// A face beside the edge with room around it.
pub(super) struct Side<'a> {
    pub(super) carrier: &'a Carrier,
    /// Sign that turns the normal of the surface out of the material.
    pub(super) out: f64,
}

/// The point of a side under another point.
struct Foot {
    uv: Uv,
    point: V3,
    normal: V3,
    /// Height of the other point over the material.
    height: f64,
}

impl Side<'_> {
    fn foot(&self, p: V3, start: Uv) -> Result<Foot> {
        let [uv, _] = self.carrier.far_foot(p, [0.; 3], start)?;
        let [point, du, dv] = self.carrier.jet(uv)?;
        let normal = unit(scale(cross(du, dv), self.out))
            .ok_or_else(|| refused("A face has no normal beside the edge"))?;
        Ok(Foot {
            uv,
            point,
            normal,
            height: dot(sub(p, point), normal),
        })
    }

    /// Whether the foot is the nearest point around, so that a ball does not cut the face.
    fn nearest(&self, center: V3, foot: Uv, radius: f64) -> Result<bool> {
        let [_, du, dv] = self.carrier.jet(foot)?;
        let step = |d: V3| 1e-2 * radius / norm(d).max(1e-300);
        for by in [[step(du), 0.], [0., step(dv)]] {
            for k in [1., -1.] {
                let at = [foot[0] + k * by[0], foot[1] + k * by[1]];
                if dist(self.carrier.point(at)?, center) < radius * (1. - 1e-7) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

impl Side<'_> {
    /// A direction along the face in its parameters.
    fn speed(&self, foot: &Foot, along: V3) -> Result<Option<Uv>> {
        let [_, du, dv] = self.carrier.jet(foot.uv)?;
        let [e, f, g] = [dot(du, du), dot(du, dv), dot(dv, dv)];
        let [p, q] = [dot(along, du), dot(along, dv)];
        let det = e * g - f * f;
        Ok((det > 0.).then_some([(p * g - q * f) / det, (q * e - p * f) / det]))
    }

    /// How the face bends out of the material in a direction along it.
    fn bend(&self, foot: &Foot, along: V3) -> Result<f64> {
        let [x, y] = (self.speed(foot, along)?)
            .ok_or_else(|| refused("A face has no curvature beside the edge"))?;
        let rise = self.carrier.rise(foot.uv, foot.normal)?;
        Ok(x * (x * rise[0][0] + y * rise[0][1]) + y * (x * rise[1][0] + y * rise[1][1]))
    }

    /// Whether the face runs around a ball along the edge.
    fn around(&self, center: V3, foot: &Foot, along: V3, radius: f64) -> Result<bool> {
        let Some(speed) = self.speed(foot, along)? else {
            return Ok(false);
        };
        let step = speed.map(|x| 1e-2 * radius * x);
        for k in [1., -1.] {
            let at = [foot.uv[0] + k * step[0], foot.uv[1] + k * step[1]];
            if (dist(self.carrier.point(at)?, center) - radius).abs() <= 1e-9 * radius {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What replaces the edge at one place of the spine.
#[derive(Clone, Debug)]
pub(super) struct Station {
    pub(super) center: V3,
    /// Where the new face leaves both sides.
    pub(super) contacts: [V3; 2],
    pub(super) uv: [Uv; 2],
    pub(super) middle: Middle,
}

/// The shape of the new face across the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Across {
    Flat,
    Arc,
    /// With the curvature of both sides at its ends.
    Blend,
}

/// Control points of a section between its ends.
#[derive(Clone, Debug)]
pub(super) enum Middle {
    None,
    /// One with its weight.
    Arc(V3, f64),
    /// Four of a quintic, from the right side to the left.
    Blend([V3; 4]),
}

/// Where a quintic section leaves the tangents, as shares of their length up to the point
/// where they meet. In a square corner of two planes its least radius of curvature is four
/// fifths of that of the round.
const LEAVE: [f64; 2] = [0.3, 0.65];

impl Station {
    /// All controls across the new face from the right side to the left: the points and,
    /// for an arc, the middle one times its weight and the weight.
    pub(super) fn row(&self) -> Vec<f64> {
        let mut out = self.contacts[1].to_vec();
        match &self.middle {
            Middle::None => {}
            Middle::Arc(m, w) => {
                out.extend(scale(*m, *w));
                out.push(*w);
            }
            Middle::Blend(points) => out.extend(points.iter().flatten()),
        }
        out.extend(self.contacts[0]);
        out
    }
}

/// The control points of a row with their weights, from the right side to the left.
pub(super) fn controls(row: &[f64]) -> Vec<(V3, f64)> {
    let three = |i: usize| [row[i], row[i + 1], row[i + 2]];
    if row.len() == 10 {
        let w = row[6];
        vec![(three(0), 1.), (scale(three(3), 1. / w), w), (three(7), 1.)]
    } else {
        (0..row.len() / 3).map(|i| (three(3 * i), 1.)).collect()
    }
}

/// The largest distance between the sections of two rows.
pub(super) fn apart(a: &[f64], b: &[f64]) -> f64 {
    let place = |points: &[(V3, f64)], t: f64| -> V3 {
        let mut all: Vec<[f64; 4]> = (points.iter())
            .map(|(p, w)| [p[0] * w, p[1] * w, p[2] * w, *w])
            .collect();
        while all.len() > 1 {
            all = (all.windows(2))
                .map(|x| std::array::from_fn(|k| x[0][k] + (x[1][k] - x[0][k]) * t))
                .collect();
        }
        let [x, y, z, w] = all[0];
        [x / w, y / w, z / w]
    };
    let (a, b) = (controls(a), controls(b));
    let shares: &[f64] = match a.len() {
        2 => &[0., 1.],
        3 => &[0., 0.5, 1.],
        _ => &[0., 0.15, 0.35, 0.5, 0.65, 0.85, 1.],
    };
    (shares.iter())
        .map(|t| dist(place(&a, *t), place(&b, *t)))
        .fold(0., f64::max)
}

pub(super) struct Roller<'a> {
    pub(super) spine: &'a Spine<'a>,
    pub(super) sides: [Side<'a>; 2],
    pub(super) law: &'a Law,
    pub(super) across: Across,
    /// Material fills more than half of the space around the edge.
    pub(super) inner: bool,
}

fn too_large() -> Error {
    refused("The size is too large for the faces beside the edge; choose a smaller one")
}

/// Two directions across another.
fn across(axis: V3) -> [V3; 2] {
    let least = (0..3)
        .min_by(|a, b| axis[*a].abs().total_cmp(&axis[*b].abs()))
        .unwrap_or(0);
    let mut e = [0.; 3];
    e[least] = 1.;
    let x = cross(axis, e);
    let x = scale(x, 1. / norm(x));
    [x, cross(axis, x)]
}

impl Roller<'_> {
    /// Height of the center over both sides.
    fn goal(&self, s: f64) -> Result<f64> {
        let size = self.law.size(s)?;
        Ok(if self.inner { size } else { -size })
    }

    /// Parameters of both sides at the edge.
    fn seed(&self, s: f64) -> Result<[Uv; 2]> {
        let place = self.spine.at(s)?;
        let mut out = [[0.; 2]; 2];
        for (k, out) in out.iter_mut().enumerate() {
            *out = self.sides[k].carrier.near(place.point)?;
        }
        Ok(out)
    }

    /// The new section across the spine at a clock, from the one of a place nearby.
    pub(super) fn station(&self, s: f64, known: Option<&Station>) -> Result<Station> {
        if self.across == Across::Flat {
            self.flat(s, known)
        } else {
            self.ball(s, known)
        }
    }

    fn ball(&self, s: f64, known: Option<&Station>) -> Result<Station> {
        let place = self.spine.at(s)?;
        let (goal, radius) = (self.goal(s)?, self.law.size(s)?);
        let e = across(place.along);
        let uv = match known {
            Some(k) => k.uv,
            None => self.seed(s)?,
        };
        let mut x = known.map_or([0.; 2], |k| e.map(|e| dot(e, sub(k.center, place.point))));
        let around = |x: Uv| add(place.point, add(scale(e[0], x[0]), scale(e[1], x[1])));
        let feet = |x: Uv, uv: [Uv; 2]| -> Result<[Foot; 2]> {
            let p = around(x);
            Ok([self.sides[0].foot(p, uv[0])?, self.sides[1].foot(p, uv[1])?])
        };
        let miss = |f: &[Foot; 2]| -> Uv { [f[0].height - goal, f[1].height - goal] };
        let far = |m: Uv| m[0].abs().max(m[1].abs());
        let mut now = feet(x, uv)?;
        for _ in 0..60 {
            let m = miss(&now);
            if far(m) <= 1e-14 * radius.max(norm(place.point)) {
                break;
            }
            let j = [0, 1].map(|k| e.map(|e| dot(now[k].normal, e)));
            let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
            if det.abs() <= 1e-6 {
                return Err(too_large());
            }
            let step = [
                (m[0] * j[1][1] - m[1] * j[0][1]) / det,
                (j[0][0] * m[1] - j[1][0] * m[0]) / det,
            ];
            let mut share = 1f64.min(2. * radius / step[0].hypot(step[1]).max(1e-300));
            let mut better = None;
            while share > 1e-3 {
                let to = [x[0] - share * step[0], x[1] - share * step[1]];
                if let Ok(next) = feet(to, now.each_ref().map(|f| f.uv))
                    && far(miss(&next)) < far(m)
                {
                    better = Some((to, next));
                    break;
                }
                share *= 0.5;
            }
            let Some((to, next)) = better else { break };
            (x, now) = (to, next);
        }
        if far(miss(&now)) > 1e-10 * radius.max(1.) {
            return Err(too_large());
        }
        let center = around(x);
        for (side, foot) in self.sides.iter().zip(&now) {
            if !side.nearest(center, foot.uv, radius)? {
                return Err(too_large());
            }
        }
        for k in (0..2).filter(|_| self.law.even()) {
            if self.sides[k].around(center, &now[k], place.along, radius)? {
                // The ball touches this side along an arc: the place in the plane counts.
                let rest = sub(place.point, center);
                let rest = sub(rest, scale(place.along, dot(rest, place.along)));
                let other = scale(sub(now[1 - k].point, center), 1. / radius);
                let toward =
                    unit(sub(rest, scale(other, dot(rest, other)))).ok_or_else(too_large)?;
                let seed = self.sides[k].carrier.near(place.point)?;
                let nudged = add(center, scale(toward, 0.5 * radius));
                let foot = self.sides[k].foot(nudged, seed)?;
                if (dist(foot.point, center) - radius).abs() > 1e-7 * radius.max(1.) {
                    return Err(too_large());
                }
                now[k] = foot;
            }
        }
        let [a, b] = now.each_ref().map(|f| sub(f.point, center));
        let cos = dot(a, b) / (norm(a) * norm(b));
        let weight = (0.5 * (1. + cos)).max(0.).sqrt();
        if weight < 0.02 {
            return Err(refused("The edge is too sharp to be rounded"));
        }
        let apex = add(center, scale(add(a, b), 1. / (1. + cos)));
        let middle = if self.across == Across::Blend {
            let edge = place.point;
            let [left, right] = [0, 1].map(|k| self.leave(k, &now[k], [apex, edge]));
            let ([p, q], [r, s]) = (left?, right?);
            Middle::Blend([r, s, q, p])
        } else {
            Middle::Arc(apex, weight)
        };
        Ok(Station {
            center,
            contacts: now.each_ref().map(|f| f.point),
            uv: now.each_ref().map(|f| f.uv),
            middle,
        })
    }

    /// The two controls after an end of a section that goes on with the curvature of its side.
    fn leave(&self, k: usize, foot: &Foot, [apex, edge]: [V3; 2]) -> Result<[V3; 2]> {
        let to = sub(apex, foot.point);
        // A side that bends toward the ball ends at the edge long before the tangents meet.
        let far = norm(to);
        let own = dot(sub(edge, foot.point), to) / far;
        if own <= 0. {
            return Err(too_large());
        }
        let to = scale(to, ((1. + (far / own).powi(4)) / 2.).powf(-0.25));
        let bend = self.sides[k].bend(foot, unit(to).ok_or_else(too_large)?)?;
        let [near, far] = LEAVE;
        let out = 1.25 * bend * dot(to, to) * near * near;
        Ok([
            add(foot.point, scale(to, near)),
            add(add(foot.point, scale(to, far)), scale(foot.normal, out)),
        ])
    }

    fn flat(&self, s: f64, known: Option<&Station>) -> Result<Station> {
        let size = self.law.size(s)?;
        let place = self.spine.at(s)?;
        let start = match known {
            Some(k) => k.uv,
            None => self.seed(s)?,
        };
        let (mut contacts, mut uv) = ([[0.; 3]; 2], [[0.; 2]; 2]);
        for k in 0..2 {
            let own = self.sides[k].foot(place.point, start[k])?;
            // Along the face, away from the edge: the material of a side is on its left.
            let along = if k == 0 {
                place.along
            } else {
                scale(place.along, -1.)
            };
            let mut into =
                unit(cross(own.normal, along)).ok_or_else(|| refused("The edge has no side"))?;
            let mut foot = self.sides[k].foot(add(place.point, scale(into, size)), own.uv)?;
            for _ in 0..60 {
                if foot.height.abs() <= 1e-14 * size.max(norm(place.point)) {
                    break;
                }
                let turned = cross(place.along, into);
                let slope = size * dot(foot.normal, turned);
                if slope.abs() < 1e-3 * size {
                    return Err(too_large());
                }
                let (sin, cos) = (-foot.height / slope).clamp(-0.5, 0.5).sin_cos();
                into = add(scale(into, cos), scale(turned, sin));
                foot = self.sides[k].foot(add(place.point, scale(into, size)), foot.uv)?;
            }
            if foot.height.abs() > 1e-10 * size.max(1.) {
                return Err(too_large());
            }
            (contacts[k], uv[k]) = (foot.point, foot.uv);
        }
        Ok(Station {
            center: place.point,
            contacts,
            uv,
            middle: Middle::None,
        })
    }

    /// Where the new face leaves a side along an edge that goes away from the spine there:
    /// the share of that edge from its end at the spine, the point and the clock.
    pub(super) fn crossing(
        &self,
        k: usize,
        (away, end): (&Curve, usize),
        clock: f64,
    ) -> Result<(f64, V3, f64)> {
        let [a, b] = away.domain();
        let mut length = 0.;
        let mut last = piece_of(away, a)?;
        for i in 1..=32 {
            let p = piece_of(away, a + (b - a) * f64::from(i) / 32.)?;
            length += dist(last, p);
            last = p;
        }
        let mut uv = self.seed(clock)?;
        let place = self.spine.at(clock)?;
        let normal = self.sides[k].foot(place.point, uv[k])?.normal;
        let into = scale(cross(normal, place.along), [1., -1.][k]);
        let leads = scale(heading(away, [a, b][end])?, [1., -1.][end]);
        // Around an inner corner of the side the edge has to go on backwards.
        let back = dot(leads, into) < 0.;
        let (way, most) = if back {
            (-1., 6. * self.law.size(clock)? / length)
        } else {
            (1., 1.)
        };
        let long = if back {
            let shares = [[-most, 1.], [0., 1. + most]][end];
            Some(stretch(away, shares).map_err(|e| if is_cancelled(&e) { e } else { too_far() })?)
        } else {
            None
        };
        let at = |share: f64| {
            let by = way * (b - a) * share;
            piece_of(long.as_ref().unwrap_or(away), [a + by, b - by][end])
        };
        let mut miss = |share: f64, s: f64| -> Result<(f64, V3, f64)> {
            let p = at(share)?;
            if self.across == Across::Flat {
                let s = self.spine.under(p, s)?;
                return Ok((dist(p, self.spine.at(s)?.point) - self.law.size(s)?, p, s));
            }
            let own = self.sides[k].foot(p, uv[k])?;
            let mut s = s;
            let mut center = p;
            // The ball grows along the edge, so its place and its size settle together.
            for _ in 0..60 {
                center = add(p, scale(own.normal, self.goal(s)?));
                let next = self.spine.under(center, s)?;
                let by = (next - s).abs();
                s = next;
                if self.law.even() || by <= 1e-14 * self.spine.total {
                    break;
                }
            }
            let goal = self.goal(s)?;
            let other = self.sides[1 - k].foot(center, uv[1 - k])?;
            (uv[k], uv[1 - k]) = (own.uv, other.uv);
            Ok(((other.height - goal) * goal.signum(), p, s))
        };
        let step = (self.law.size(clock)? / (8. * length)).min(0.125);
        let (mut low, mut s) = (0., clock);
        let mut high = None;
        while high.is_none() && low < most {
            let share = (low + step).min(most);
            let (over, _, next) = miss(share, s)?;
            if over >= 0. {
                high = Some(share);
            } else {
                (low, s) = (share, next);
            }
        }
        let mut high = high.ok_or_else(too_far)?;
        for _ in 0..60 {
            let middle = f64::midpoint(low, high);
            if middle <= low || middle >= high {
                break;
            }
            let (over, _, next) = miss(middle, s)?;
            if over >= 0. {
                high = middle;
            } else {
                (low, s) = (middle, next);
            }
        }
        if high >= (1. - 1e-9) * most {
            return Err(too_far());
        }
        let (_, p, s) = miss(high, s)?;
        Ok((way * high, p, s))
    }

    /// The controls across the new face over a stretch of the spine, as one curve.
    pub(super) fn sweep(
        &self,
        range: Uv,
        still: [bool; 2],
        tolerance: f64,
        guard: &mut BudgetGuard,
    ) -> Result<(Curve, Vec<(f64, Station)>)> {
        let breaks = self.spine.breaks(range)?;
        let mut known: Vec<(f64, Station)> = Vec::new();
        // Along the spine first, so that every other place starts beside a known one.
        let steps = 32.max(breaks.len());
        for i in 0..=steps {
            guard.tick()?;
            let share = (i as f64 + 0.5 * f64::from(u8::from(i == 0))
                - 0.5 * f64::from(u8::from(i == steps)))
                / steps as f64;
            let s = range[0] + (range[1] - range[0]) * share;
            let station = self.station(s, known.last().map(|k| &k.1))?;
            known.push((s, station));
        }
        let near = |s: f64| -> &Station {
            let i = known.partition_point(|k| k.0 < s);
            let (a, b) = (&known[i.saturating_sub(1)], &known[i.min(steps)]);
            if (s - a.0).abs() < (b.0 - s).abs() {
                &a.1
            } else {
                &b.1
            }
        };
        let row = |s: f64| -> Result<Vec<f64>> { Ok(self.station(s, Some(near(s)))?.row()) };
        let mut jet = |s: f64, beside: f64| -> Result<(Vec<f64>, Vec<f64>)> {
            const WAYS: [[f64; 5]; 5] = [
                [-25., 48., -36., 16., -3.],
                [-3., -10., 18., -6., 1.],
                [1., -8., 0., 8., -1.],
                [-1., 6., -18., 10., 3.],
                [3., -16., 36., -48., 25.],
            ];
            // Differences between places without a joint among them.
            let i = breaks
                .partition_point(|b| *b <= f64::midpoint(s, beside))
                .clamp(1, breaks.len() - 1);
            let (low, high) = (breaks[i - 1], breaks[i]);
            let h = 1e-3 * (high - low);
            let before = (((s - low) / h + 1e-6).floor().min(2.)) as usize;
            let after = (((high - s) / h + 1e-6).floor().min(2.)) as usize;
            let m = if after < 2 { 4 - after } else { before };
            // Edges may meet with a tiny bend; a piece takes only its own side of it.
            let within = 1e-13 * self.spine.total;
            let row = |s: f64| row(s.clamp(low + within, high - within));
            let here = row(s)?;
            let mut slope = vec![0.; here.len()];
            for (j, way) in WAYS[m].iter().enumerate() {
                if *way == 0. {
                    continue;
                }
                let there = if j == m {
                    here.clone()
                } else {
                    row(s + (j as f64 - m as f64) * h)?
                };
                for (x, y) in slope.iter_mut().zip(there) {
                    *x += way * y / (12. * h);
                }
            }
            Ok((here, slope))
        };
        let curve = fit_beside(
            &breaks,
            tolerance,
            guard,
            &mut jet,
            &mut |_, near, exact| Ok(apart(near, exact)),
        )?;
        let mut ends = Vec::new();
        for s in range {
            ends.push((s, self.station(s, Some(near(s)))?));
        }
        let last = ends.pop();
        known.splice(0..0, ends);
        known.extend(last);
        // The ball must roll forward on both sides.
        for w in known.windows(2) {
            let along = self.spine.at(f64::midpoint(w[0].0, w[1].0))?.along;
            for k in (0..2).filter(|k| !still[*k]) {
                let by = sub(w[1].1.contacts[k], w[0].1.contacts[k]);
                if dot(by, along) <= 0. {
                    return Err(too_large());
                }
            }
        }
        Ok((curve, known))
    }
}
