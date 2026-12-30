//! The curve in which a new carrier meets the carrier of a neighbouring face.
//! It follows the edge it replaces: the point for parameter `t` lies in the
//! plane across that edge at `t`, so the branch, the direction and both ends
//! are those of the old edge. The section with a plane of a surface ruled
//! through one point (cylinder, cone, any extrusion) is exact. Everything else
//! is a quintic spline checked against both surfaces; the caller certifies it.
use super::spline::{breaks, fit};
use super::*;

#[path = "section/rulings.rs"]
mod rulings;
#[path = "section/turns.rs"]
mod turns;
use rulings::{center, image};
pub(crate) use turns::{closed, seam_away, unrolled, widen};

type V3 = [f64; 3];
type Uv = [f64; 2];

/// Newton steps of one point.
const STEPS: usize = 40;
/// Largest distance between two solved points of the same section, as a share
/// of the edge parameter. Closer points keep Newton on one branch.
const STRIDE: f64 = 1. / 32.;
const SEEDS_PER_SPAN: usize = 6;
/// Step to a neighbouring parameter, as a share of the domain.
const NEXT: f64 = 1e-9;

fn refused(message: impl Into<String>) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

fn at(p: &[f64]) -> V3 {
    [p[0], p[1], p[2]]
}

pub(crate) fn domains(s: &Surface) -> [Uv; 2] {
    [
        knot_domain(&s.knots_u, s.degree_u),
        knot_domain(&s.knots_v, s.degree_v),
    ]
}

fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for k in 0..N {
        let pivot = (k..N).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        a.swap(k, pivot);
        b.swap(k, pivot);
        let size = a[k].iter().fold(0f64, |m, x| m.max(x.abs()));
        if size == 0. || a[k][k].abs() <= size * 1e-12 {
            return None;
        }
        for i in k + 1..N {
            let factor = a[i][k] / a[k][k];
            for j in k..N {
                a[i][j] -= factor * a[k][j];
            }
            b[i] -= factor * b[k];
        }
    }
    for k in (0..N).rev() {
        b[k] = (b[k] - (k + 1..N).map(|j| a[k][j] * b[j]).sum::<f64>()) / a[k][k];
    }
    b.iter().all(|x| x.is_finite()).then_some(b)
}

/// Damped Newton. `f` gives the residual in millimetres and its Jacobian, and
/// moves the unknowns back into their domain first.
fn newton<const N: usize>(
    mut x: [f64; N],
    size: f64,
    mut f: impl FnMut(&mut [f64; N]) -> Result<([f64; N], [[f64; N]; N])>,
) -> Result<Option<[f64; N]>> {
    let length = |r: &[f64; N]| r.iter().fold(0f64, |n, x| n.hypot(*x));
    let (mut r, mut j) = f(&mut x)?;
    for _ in 0..STEPS {
        let old = length(&r);
        if old <= size * 1e-14 {
            break;
        }
        let Some(step) = solve(j, r) else {
            return Ok(None);
        };
        let mut scale = 1.;
        loop {
            let mut next = std::array::from_fn(|k| x[k] - scale * step[k]);
            let (r1, j1) = f(&mut next)?;
            if length(&r1) < old {
                (x, r, j) = (next, r1, j1);
                break;
            }
            scale *= 0.5;
            if scale < 1e-3 {
                return Ok((old <= size * 1e-10).then_some(x));
            }
        }
    }
    Ok((length(&r) <= size * 1e-10).then_some(x))
}

/// A surface with its analytic continuation around it, in the same parameters.
pub(crate) struct Carrier {
    pub(crate) surface: Surface,
    pub(crate) native: [Uv; 2],
    room: [Uv; 2],
    size: f64,
}

impl Carrier {
    pub(crate) fn new(surface: &Surface) -> Result<Self> {
        let native = domains(surface);
        let mut wide = surface.clone();
        for (axis, closed) in closed(surface).into_iter().enumerate() {
            let [a, b] = native[axis];
            if closed {
                continue;
            }
            // Each end by itself: a cone has room only away from its apex.
            for share in [[1., 0.], [0., 1.]] {
                for part in [1., 0.5, 0.25, 0.1, 0.02] {
                    let by = part * (b - a);
                    if let Ok(next) = widen(&wide, axis, [a - share[0] * by, b + share[1] * by]) {
                        wide = next;
                        break;
                    }
                }
            }
        }
        let bounds = surface.bounds()?;
        let size = (0..3)
            .map(|k| bounds.max[k] - bounds.min[k])
            .fold(1e-3, f64::max);
        Ok(Self {
            room: domains(&wide),
            surface: wide,
            native,
            size,
        })
    }

    fn inside(&self, uv: &mut [f64]) {
        for (x, [a, b]) in uv.iter_mut().zip(self.room) {
            *x = x.clamp(a, b);
        }
    }

    pub(crate) fn point(&self, mut uv: Uv) -> Result<V3> {
        self.inside(&mut uv);
        Ok(self.surface.evaluate_validated(uv[0], uv[1])?.point)
    }

    pub(crate) fn jet(&self, [u, v]: Uv) -> Result<[V3; 3]> {
        let value = self.surface.evaluate_validated(u, v)?;
        // Quarters of a circle meet at a full knot without a derivative of
        // their own; the tangents next to it are the same.
        let beside = || {
            let next = |x: f64, [a, b]: Uv| {
                let h = NEXT * (b - a);
                if x + h > b { x - h } else { x + h }
            };
            let near = self
                .surface
                .evaluate_validated(next(u, self.room[0]), next(v, self.room[1]))
                .ok()?;
            near.first_derivatives()
        };
        let (du, dv) = value
            .first_derivatives()
            .or_else(beside)
            .ok_or_else(|| refused("A surface has no tangent plane on the new boundary"))?;
        Ok([value.point, du, dv])
    }

    /// The nearest of a grid of points, to start from.
    pub(crate) fn near(&self, p: V3) -> Result<Uv> {
        let knots = |k: &[f64], [a, b]: Uv| {
            // A smooth continuation leaves no knots at the old ends.
            let inner = k.iter().copied().filter(|&x| a < x && x < b);
            let mut stations: Vec<f64> = std::iter::once(a).chain(inner).chain([b]).collect();
            stations.dedup();
            let between = |w: &[f64]| {
                let (x, d) = (w[0], w[1] - w[0]);
                (0..SEEDS_PER_SPAN).map(move |i| x + d * i as f64 / SEEDS_PER_SPAN as f64)
            };
            let mut all: Vec<f64> = stations.windows(2).flat_map(between).collect();
            all.push(b);
            all
        };
        let vs = knots(&self.surface.knots_v, self.native[1]);
        let mut best = (f64::INFINITY, [0.; 2]);
        for u in knots(&self.surface.knots_u, self.native[0]) {
            for &v in &vs {
                let far = dist(self.surface.evaluate_validated(u, v)?.point, p);
                if far < best.0 {
                    best = (far, [u, v]);
                }
            }
        }
        Ok(best.1)
    }

    /// Second derivatives along a direction, from the tangents on both sides.
    pub(crate) fn rise(&self, uv: Uv, along: V3) -> Result<[[f64; 2]; 2]> {
        let mut out = [[0.; 2]; 2];
        for (axis, row) in out.iter_mut().enumerate() {
            let [a, b] = self.room[axis];
            let h = 1e-5 * (self.native[axis][1] - self.native[axis][0]);
            let place = |x: f64| {
                let mut at = uv;
                at[axis] = x.clamp(a, b);
                at
            };
            let (from, to) = (place(uv[axis] - h), place(uv[axis] + h));
            let [_, du, dv] = self.jet(from)?;
            let [_, eu, ev] = self.jet(to)?;
            let by = to[axis] - from[axis];
            *row = [dot(sub(eu, du), along) / by, dot(sub(ev, dv), along) / by];
        }
        Ok(out)
    }

    /// Parameters of the point of the surface under `p`, with their speeds
    /// when `p` moves with `speed`.
    pub(crate) fn foot(&self, p: V3, speed: V3, start: Uv) -> Result<[Uv; 2]> {
        self.foot_by(p, speed, start, &[false])
    }

    /// The same for a point that may be far from a bent surface: its bend counts then. It
    /// costs four more places a step.
    pub(crate) fn far_foot(&self, p: V3, speed: V3, start: Uv) -> Result<[Uv; 2]> {
        self.foot_by(p, speed, start, &[false, true])
    }

    fn foot_by(&self, p: V3, speed: V3, start: Uv, ways: &[bool]) -> Result<[Uv; 2]> {
        let mut nearest = (f64::INFINITY, start);
        let mut found = None;
        for &bent in ways {
            found = newton(nearest.1, self.size, |uv| {
                self.inside(uv);
                let [q, du, dv] = self.jet(*uv)?;
                let mut metric = [[dot(du, du), dot(du, dv)], [dot(du, dv), dot(dv, dv)]];
                if bent {
                    let rise = self.rise(*uv, sub(q, p))?;
                    for (row, by) in metric.iter_mut().zip(rise) {
                        *row = [row[0] + by[0], row[1] + by[1]];
                    }
                }
                // Scaled to millimetres along each direction.
                let scale = [norm(du).max(1e-300), norm(dv).max(1e-300)];
                let r: Uv = std::array::from_fn(|i| dot([du, dv][i], sub(q, p)) / scale[i]);
                if r[0].hypot(r[1]) < nearest.0 {
                    nearest = (r[0].hypot(r[1]), *uv);
                }
                Ok((r, std::array::from_fn(|i| metric[i].map(|x| x / scale[i]))))
            })?;
            if found.is_some() || nearest.0 <= self.size * 1e-8 {
                break;
            }
        }
        // A point beside the seam of a closed surface has its foot beyond it.
        let mut uv = match found {
            Some(uv) => uv,
            None if nearest.0 <= self.size * 1e-8 => nearest.1,
            None => return Err(refused("The new boundary has no point on a carrier")),
        };
        self.inside(&mut uv);
        let [_, du, dv] = self.jet(uv)?;
        let metric = [[dot(du, du), dot(du, dv)], [dot(du, dv), dot(dv, dv)]];
        let slope = solve(metric, [dot(du, speed), dot(dv, speed)])
            .ok_or_else(|| refused("A carrier is singular on the new boundary"))?;
        Ok([uv, slope])
    }

    pub(crate) fn plane(&self) -> Option<PlaneFrame> {
        plane_frame(&self.surface)
    }

    pub(crate) fn is_plane(&self) -> bool {
        self.plane().is_some()
    }

    /// Where a curve, continued past its ends, meets the surface: the curve
    /// parameter and the surface parameters.
    pub(crate) fn meet(&self, curve: &Curve, start: f64) -> Result<Option<(f64, Uv)>> {
        let old = curve.evaluate_validated(start)?.point;
        self.pierced(curve, (start, self.near(at(&old))?))
    }

    /// The same from a known place.
    pub(crate) fn pierced(
        &self,
        curve: &Curve,
        (start, [u, v]): (f64, Uv),
    ) -> Result<Option<(f64, Uv)>> {
        let [a, b] = curve.domain();
        let found = newton([start, u, v], self.size, |x| {
            x[0] = x[0].clamp(a, b);
            self.inside(&mut x[1..]);
            let (c, d) = moving(curve, x[0])?;
            let [q, du, dv] = self.jet([x[1], x[2]])?;
            let j = std::array::from_fn(|k| [-d[k], du[k], dv[k]]);
            Ok((sub(q, c), j))
        })?;
        Ok(found.map(|[t, u, v]| (t, [u, v])))
    }

    /// The point of the section of two carriers in a plane.
    pub(crate) fn across(
        [first, second]: [&Self; 2],
        [p, q]: [Uv; 2],
        origin: V3,
        normal: V3,
    ) -> Result<Option<[Uv; 2]>> {
        let size = first.size.max(second.size);
        let found = newton([p[0], p[1], q[0], q[1]], size, |x| {
            plane_system([first, second], x, origin, normal)
        })?;
        Ok(found.map(|x| [[x[0], x[1]], [x[2], x[3]]]))
    }
}

/// Two points of the carriers against each other and against a plane.
fn plane_system(
    [first, second]: [&Carrier; 2],
    x: &mut [f64; 4],
    origin: V3,
    normal: V3,
) -> Result<([f64; 4], [[f64; 4]; 4])> {
    first.inside(&mut x[..2]);
    second.inside(&mut x[2..]);
    let [a, au, av] = first.jet([x[0], x[1]])?;
    let [b, bu, bv] = second.jet([x[2], x[3]])?;
    let gap = sub(a, b);
    let row = |k: usize| [au[k], av[k], -bu[k], -bv[k]];
    let across = [dot(normal, au), dot(normal, av), 0., 0.];
    let r = [gap[0], gap[1], gap[2], dot(normal, sub(a, origin))];
    Ok((r, [row(0), row(1), row(2), across]))
}

/// The point where three carriers meet.
pub(crate) fn corner(three: [(&Carrier, Uv); 3]) -> Result<V3> {
    let start = std::array::from_fn(|k| three[k / 2].1[k % 2]);
    let size = three.iter().fold(0f64, |m, (c, _)| m.max(c.size));
    let found = newton::<6>(start, size, |x| {
        let mut jets = [[[0.; 3]; 3]; 3];
        for (k, (carrier, _)) in three.iter().enumerate() {
            carrier.inside(&mut x[2 * k..2 * k + 2]);
            jets[k] = carrier.jet([x[2 * k], x[2 * k + 1]])?;
        }
        let mut rows = ([0.; 6], [[0.; 6]; 6]);
        for row in 0..6 {
            // The first surface against each of the other two.
            let (other, axis) = (1 + row / 3, row % 3);
            rows.0[row] = jets[0][0][axis] - jets[other][0][axis];
            for side in 0..2 {
                rows.1[row][side] = jets[0][1 + side][axis];
                rows.1[row][2 * other + side] = -jets[other][1 + side][axis];
            }
        }
        Ok(rows)
    })?;
    let x = found.ok_or_else(|| refused("Three faces around a corner have no common point"))?;
    Ok(three[0].0.jet([x[0], x[1]])?[0])
}

/// Point and velocity of a curve.
fn moving(curve: &Curve, t: f64) -> Result<(V3, V3)> {
    let value = curve.evaluate_validated(t)?;
    let beside = || {
        let [a, b] = curve.domain();
        let h = NEXT * (b - a);
        curve
            .evaluate_validated(if t + h > b { t - h } else { t + h })
            .ok()?
            .d1
    };
    let d = value
        .d1
        .or_else(beside)
        .ok_or_else(|| refused("An edge stands still at one of its points"))?;
    Ok((at(&value.point), at(&d)))
}

#[derive(Clone, Copy)]
pub(crate) struct Station {
    pub(crate) t: f64,
    /// Parameters on the new carrier and on the neighbour.
    pub(crate) uv: [Uv; 2],
}

/// An end of a section where both carriers have one tangent plane.
#[derive(Clone, Copy)]
pub(crate) struct Touch {
    pub(crate) at: Station,
    pub(crate) point: V3,
    /// Direction of the section there.
    pub(crate) along: V3,
}

/// The two carriers and the edge whose place their section takes.
pub(crate) struct Section<'a> {
    pub(crate) carriers: [&'a Carrier; 2],
    pub(crate) old: &'a Curve,
    /// Displacement of the two ends of the edge.
    pub(crate) shift: [V3; 2],
    pub(crate) stations: Vec<Station>,
    pub(crate) touches: Vec<Touch>,
}

impl Section<'_> {
    /// The plane across the old edge: origin, unit normal and their speeds.
    fn plane(&self, t: f64) -> Result<[V3; 4]> {
        let [a, b] = self.old.domain();
        let direction = |t: f64| -> Result<V3> {
            let (_, d) = moving(self.old, t)?;
            let length = norm(d);
            if length <= 1e-12 {
                return Err(refused("An edge stands still at one of its points"));
            }
            Ok(mul(d, 1. / length))
        };
        let (point, speed) = moving(self.old, t)?;
        let share = (t - a) / (b - a);
        let origin = add(
            point,
            add(mul(self.shift[0], 1. - share), mul(self.shift[1], share)),
        );
        let drift = mul(sub(self.shift[1], self.shift[0]), 1. / (b - a));
        // The turn of the normal inside one knot span; it only shapes the fit.
        let h = 1e-5 * (b - a);
        let ahead = self.old.knots.iter().any(|&k| k > t && k < t + h) || t + h > b;
        let step = if ahead { -h } else { h };
        let normal = direction(t)?;
        let turn = mul(sub(direction(t + step)?, normal), 1. / step);
        Ok([origin, normal, add(speed, drift), turn])
    }

    /// Solve one station starting from the nearest one already known.
    pub(crate) fn station(&mut self, t: f64, start: Option<[Uv; 2]>) -> Result<(V3, V3)> {
        let [origin, normal, speed, turn] = self.plane(t)?;
        let [first, second] = self.carriers;
        if let Some(touch) = self.touches.iter().find(|x| x.at.t == t) {
            let speed = dot(normal, speed) - dot(turn, sub(touch.point, origin));
            let across = dot(normal, touch.along);
            return Ok((touch.point, mul(touch.along, speed / across)));
        }
        let slot = self.stations.partition_point(|s| s.t < t);
        let near = || {
            let around = self.stations[slot.saturating_sub(1)..].iter().take(2);
            around
                .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
                .map(|s| s.uv)
        };
        // Beside a common tangent plane two sections run close together: the old edge
        // tells them apart better than a station farther away.
        let far = |s: f64| (s - t).abs();
        let known = (self.stations.iter()).fold(f64::INFINITY, |m, s| m.min(far(s.t)));
        let beside = (self.touches.iter())
            .find(|x| far(x.at.t) < known)
            .and_then(|x| {
                let foot = |k: usize| self.carriers[k].foot(origin, [0.; 3], x.at.uv[k]);
                Some([foot(0).ok()?[0], foot(1).ok()?[0]])
            });
        let [p, q] = start
            .or(beside)
            .or_else(near)
            .ok_or_else(|| refused("A section has no start"))?;
        let system = |x: &mut [f64; 4]| plane_system([first, second], x, origin, normal);
        let size = first.size.max(second.size);
        let x = newton([p[0], p[1], q[0], q[1]], size, system)?.ok_or_else(|| {
            refused("The new surface does not cross a neighbour all along an edge")
        })?;
        let [a, au, av] = first.jet([x[0], x[1]])?;
        let (_, j) = system(&mut x.clone())?;
        let along = dot(normal, speed) - dot(turn, sub(a, origin));
        let slope = solve(j, [0., 0., 0., along])
            .ok_or_else(|| refused("The new surface touches a neighbour along an edge"))?;
        let here = Station {
            t,
            uv: [[x[0], x[1]], [x[2], x[3]]],
        };
        match self.stations.get_mut(slot) {
            Some(same) if same.t == t => *same = here,
            _ => self.stations.insert(slot, here),
        }
        Ok((a, add(mul(au, slope[0]), mul(av, slope[1]))))
    }

    /// Walk along the whole edge from its start.
    pub(crate) fn walk(&mut self, start: [Uv; 2], guard: &mut BudgetGuard) -> Result<()> {
        let [a, b] = self.old.domain();
        self.station(a, Some(start))?;
        let steps = (1. / STRIDE) as usize;
        for i in 1..=steps {
            guard.tick()?;
            self.station(
                if i == steps {
                    b
                } else {
                    a + (b - a) * i as f64 * STRIDE
                },
                None,
            )?;
        }
        Ok(())
    }

    /// A place between the known ones around a parameter.
    fn known(&self, t: f64, side: usize) -> Uv {
        let touches = self.touches.iter().map(|x| &x.at);
        let all = || self.stations.iter().chain(touches.clone());
        let below = (all().filter(|s| s.t <= t)).max_by(|a, b| a.t.total_cmp(&b.t));
        let above = (all().filter(|s| s.t > t)).min_by(|a, b| a.t.total_cmp(&b.t));
        match (below, above) {
            (Some(a), Some(b)) => {
                let part = (t - a.t) / (b.t - a.t);
                let (p, q) = (a.uv[side], b.uv[side]);
                std::array::from_fn(|k| p[k] + part * (q[k] - p[k]))
            }
            (Some(s), None) | (None, Some(s)) => s.uv[side],
            (None, None) => [0.; 2],
        }
    }

    /// The foot of a point of the section on one carrier, from a place beside it. The
    /// continuation of a surface may come round to another foot: then from the known places.
    fn foot_beside(
        &self,
        (t, p, speed): (f64, V3, V3),
        side: usize,
        close: Option<Uv>,
        tolerance: f64,
    ) -> Result<[Uv; 2]> {
        let carrier = self.carriers[side];
        let near = close.and_then(|uv| carrier.foot(p, speed, uv).ok());
        if let Some(found) = near
            && dist(carrier.point(found[0])?, p) <= tolerance
        {
            return Ok(found);
        }
        let found = carrier.foot(p, speed, self.known(t, side));
        found.or_else(|e| near.ok_or(e))
    }

    /// The three-dimensional curve between two known points.
    pub(crate) fn curve(
        &mut self,
        ends: [V3; 2],
        tolerance: f64,
        guard: &mut BudgetGuard,
    ) -> Result<Curve> {
        self.curve_over(&breaks(self.old), ends, tolerance, guard)
    }

    /// The same with a fitted curve divided at the given parameters at least.
    pub(crate) fn curve_over(
        &mut self,
        breaks: &[f64],
        ends: [V3; 2],
        tolerance: f64,
        guard: &mut BudgetGuard,
    ) -> Result<Curve> {
        let planes = self.carriers.map(Carrier::plane);
        if let [Some(_), Some(_)] = planes {
            let mut line = crate::line(ends[0].to_vec(), ends[1].to_vec());
            line.knots = self.old.domain().into_iter().flat_map(|t| [t; 2]).collect();
            return Ok(line);
        }
        if let Some(exact) = self.exact(planes)
            && self.follows(&exact, ends, tolerance)?
        {
            return Ok(exact);
        }
        let mut curve = fit(
            breaks,
            tolerance,
            guard,
            &mut |t| {
                let (p, d) = self.station(t, None)?;
                Ok((p.to_vec(), d.to_vec()))
            },
            &mut |_, near, true_point| Ok(dist(at(near), at(true_point))),
        )?;
        for (slot, end) in [(0, ends[0]), (curve.control_points.len() - 1, ends[1])] {
            curve.control_points[slot] = end.to_vec();
        }
        Ok(curve)
    }

    /// The section of a plane with a surface whose rulings share one point is
    /// the projective image of any curve crossing those rulings.
    fn exact(&self, planes: [Option<PlaneFrame>; 2]) -> Option<Curve> {
        let (plane, ruled) = match planes {
            [Some(plane), None] => (plane.equation(), 1),
            [None, Some(plane)] => (plane.equation(), 0),
            _ => return None,
        };
        let (center, axis) = center(&self.carriers[ruled].surface)?;
        if ruled == 1 {
            return image(self.old, plane, center);
        }
        let surface = &self.carriers[0].surface;
        let across = 1 - axis;
        let rail = surface
            .iso(
                [turns::SurfaceAxis::U, turns::SurfaceAxis::V][axis],
                domains(surface)[axis][0],
            )
            .ok()?;
        let (from, to) = (
            self.stations.first()?.uv[0][across],
            self.stations.last()?.uv[0][across],
        );
        // An end next to a knot would leave a piece too short for a direction.
        let [low, high] = rail.domain();
        let settled = |x: f64| {
            (rail.knots.iter().copied())
                .find(|k| (k - x).abs() <= 1e-5 * (high - low))
                .unwrap_or(x)
        };
        let (from, to) = (settled(from), settled(to));
        if from == to {
            return None;
        }
        let mut rail = rail.trim(from.min(to), from.max(to)).ok()?;
        if from > to {
            rail = rail.reverse().ok()?;
        }
        // On the clock of the edge.
        let ([a, b], [c, d]) = (rail.domain(), self.old.domain());
        for knot in &mut rail.knots {
            let x = (*knot - a) / (b - a);
            *knot = if x == 1. { d } else { c + x * (d - c) };
        }
        image(&rail, plane, center)
    }

    fn follows(&self, curve: &Curve, ends: [V3; 2], tolerance: f64) -> Result<bool> {
        let [a, b] = curve.domain();
        let reaches =
            |t: f64, p: V3| Ok::<_, Error>(dist(at(&curve.evaluate(t)?.point), p) <= tolerance);
        if !reaches(a, ends[0])? || !reaches(b, ends[1])? {
            return Ok(false);
        }
        for i in 0..=16 {
            let t = if i == 16 {
                b
            } else {
                a + (b - a) * f64::from(i) / 16.
            };
            let p = at(&curve.evaluate(t)?.point);
            for (side, carrier) in self.carriers.iter().enumerate() {
                let Ok([uv, _]) = carrier.foot(p, [0.; 3], self.known(t, side)) else {
                    return Ok(false);
                };
                if dist(carrier.jet(uv)?[0], p) > tolerance {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Where the curve crosses a full knot of a carrier. Quarters of a circle
    /// meet there, and the speed of the parameters bends.
    fn bends(&self, curve: &Curve, side: usize) -> Result<Vec<f64>> {
        let carrier = self.carriers[side];
        let s = &carrier.surface;
        let full = |knots: &[f64], degree: usize, [a, b]: Uv| -> Vec<f64> {
            let mut all: Vec<f64> = (knots.windows(degree))
                .filter(|w| w[0] == w[w.len() - 1] && a < w[0] && w[0] < b)
                .map(|w| w[0])
                .collect();
            all.dedup();
            all
        };
        let lines = [
            full(&s.knots_u, s.degree_u, carrier.room[0]),
            full(&s.knots_v, s.degree_v, carrier.room[1]),
        ];
        let mut out = Vec::new();
        if lines.iter().all(Vec::is_empty) {
            return Ok(out);
        }
        let place = |t: f64, start: Uv| -> Result<Uv> {
            let p = at(&curve.evaluate_validated(t)?.point);
            let near = 1e-6 * carrier.size;
            Ok(self.foot_beside((t, p, [0.; 3]), side, Some(start), near)?[0])
        };
        let [a, b] = curve.domain();
        let steps = (1. / STRIDE) as usize;
        let mut old = (a, place(a, self.known(a, side))?);
        for i in 1..=steps {
            let t = if i == steps {
                b
            } else {
                a + (b - a) * i as f64 * STRIDE
            };
            let new = (t, place(t, old.1)?);
            for (axis, lines) in lines.iter().enumerate() {
                for line in lines {
                    let from = old.1[axis] - line;
                    if from * (new.1[axis] - line) > 0. {
                        continue;
                    }
                    let (mut low, mut high) = (old, new);
                    for _ in 0..48 {
                        let t = low.0.midpoint(high.0);
                        let next = (t, place(t, low.1)?);
                        if (next.1[axis] - line) * from > 0. {
                            low = next;
                        } else {
                            high = next;
                        }
                    }
                    out.push(low.0.midpoint(high.0));
                }
            }
            old = new;
        }
        Ok(out)
    }

    /// The same curve in the parameters of one of the two carriers.
    pub(crate) fn pcurve(
        &self,
        curve: &Curve,
        side: usize,
        tolerance: f64,
        guard: &mut BudgetGuard,
    ) -> Result<Curve> {
        let carrier = self.carriers[side];
        if let Some(frame) = carrier.plane() {
            let mut flat = curve_to_uv(
                curve,
                frame.origin,
                frame.u,
                frame.v,
                frame.len_u,
                frame.len_v,
            )?;
            for p in &mut flat.control_points {
                *p = frame.scale_uv([p[0], p[1]]).to_vec();
            }
            // Only a rectangular patch has these coordinates.
            let [a, b] = curve.domain();
            let t = a.midpoint(b);
            let uv = flat.evaluate(t)?.point;
            let mut inside = [uv[0], uv[1]];
            carrier.inside(&mut inside);
            if dist(carrier.jet(inside)?[0], at(&curve.evaluate(t)?.point)) <= tolerance {
                return Ok(flat);
            }
        }
        let mut breaks = breaks(curve);
        breaks.extend(self.bends(curve, side)?);
        breaks.sort_by(f64::total_cmp);
        let [a, b] = curve.domain();
        breaks.dedup_by(|x, y| (*x - *y).abs() <= 1e-9 * (b - a));
        if let [first, .., last] = &mut breaks[..] {
            [*first, *last] = [a, b];
        }
        let mut last: Option<(f64, Uv)> = None;
        fit(
            &breaks,
            tolerance,
            guard,
            &mut |t| {
                let (p, d) = moving(curve, t)?;
                let stride = STRIDE * (curve.domain()[1] - curve.domain()[0]);
                let close = last.filter(|(s, _)| (s - t).abs() < stride).map(|x| x.1);
                let [uv, slope] = self.foot_beside((t, p, d), side, close, tolerance)?;
                last = Some((t, uv));
                Ok((uv.to_vec(), slope.to_vec()))
            },
            &mut |t, near, _| {
                let mut uv = [near[0], near[1]];
                carrier.inside(&mut uv);
                Ok(dist(carrier.jet(uv)?[0], at(&curve.evaluate(t)?.point)))
            },
        )
    }
}
