//! Follow the section of two carriers from one end to the next and write it as
//! one curve with its parameters on both faces.
use super::patches::Uv;
use super::*;
use nurbs_core::curve::Curve;
use nurbs_core::practical_operations::interpolate_curve_with_end_tangents;

/// Largest turn of the section between two points, in radians.
const TURN: f64 = 0.12;
const POINTS: usize = 6000;
/// Share of the longest step from which a node counts as reached where a
/// carrier ends at its seam.
const CLOSE: f64 = 1e-4;
/// Turn inside one starting piece of the fitted curve.
const PIECE: f64 = 0.7;

/// Where a section enters or leaves the material of a pair of faces.
#[derive(Clone, Debug)]
pub(super) struct End {
    /// Position in the list of piercings.
    pub(super) hit: usize,
    pub(super) point: V3,
    pub(super) uv: [Uv; 2],
    /// Direction of the section into both faces.
    pub(super) into: V3,
    /// Both faces have one tangent plane there.
    pub(super) touch: bool,
    pub(super) used: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Spot {
    pub(super) uv: [Uv; 2],
    pub(super) point: V3,
    pub(super) along: V3,
    /// Both faces have one tangent plane there.
    pub(super) touch: bool,
}

impl End {
    /// The start of the section that leaves here.
    pub(super) fn start(&self) -> Spot {
        Spot {
            uv: self.uv,
            point: self.point,
            along: self.into,
            touch: self.touch,
        }
    }
}

#[derive(Debug)]
pub(super) struct Trace {
    pub(super) spots: Vec<Spot>,
    /// First and last end; none for a closed section.
    pub(super) ends: Option<[usize; 2]>,
}

/// The two carriers of a pair of faces.
#[derive(Clone, Copy)]
pub(super) struct Pair<'a> {
    pub(super) carriers: [&'a Carrier; 2],
    /// Longest step along the section.
    pub(super) stride: f64,
    /// How far a piercing may lie from the section of the carriers.
    pub(super) near: f64,
}

impl Pair<'_> {
    pub(super) fn spot(&self, uv: [Uv; 2], like: Option<V3>) -> Result<Spot> {
        let [p, au, av] = self.carriers[0].jet(uv[0])?;
        let [_, bu, bv] = self.carriers[1].jet(uv[1])?;
        let mut along = unit(cross(
            unit(cross(au, av)).unwrap_or_default(),
            unit(cross(bu, bv)).unwrap_or_default(),
        ))
        .ok_or_else(|| unsupported("Two faces touch at a point of their section"))?;
        if like.is_some_and(|d| dot(d, along) < 0.) {
            along = scale(along, -1.);
        }
        Ok(Spot {
            uv,
            point: p,
            along,
            touch: false,
        })
    }

    fn ahead(&self, here: &Spot, to: V3) -> Result<Option<Spot>> {
        let start = if here.touch {
            self.feet(here.uv, to)?
        } else {
            here.uv
        };
        let Some(uv) = Carrier::across(self.carriers, start, to, here.along)? else {
            return Ok(None);
        };
        let next = self.spot(uv, Some(here.along))?;
        let turn = norm(cross(here.along, next.along)).atan2(dot(here.along, next.along));
        Ok((turn <= TURN).then_some(next))
    }

    /// The points of both carriers under a point near a common tangent plane.
    pub(super) fn feet(&self, from: [Uv; 2], p: V3) -> Result<[Uv; 2]> {
        let [first, second] = self.carriers;
        Ok([
            first.foot(p, [0.; 3], from[0])?[0],
            second.foot(p, [0.; 3], from[1])?[0],
        ])
    }

    /// The end of a section at a common tangent plane, seen from close by.
    fn arrival(here: &Spot, end: &End) -> Option<Spot> {
        let mut there = end.start();
        there.along = scale(there.along, -1.);
        let way = unit(sub(there.point, here.point))?;
        let straight = |d: V3| norm(cross(way, d)).atan2(dot(way, d)) <= TURN;
        (straight(here.along) && straight(there.along)).then_some(there)
    }

    /// An end that is all but reached, though it lies a rounding error past the
    /// seam at which the parameters of a carrier stop.
    fn beside(&self, here: &Spot, end: &End) -> Option<Spot> {
        let mut there = end.start();
        there.along = scale(there.along, -1.);
        let turn = norm(cross(here.along, there.along)).atan2(dot(here.along, there.along));
        let same = (0..2).all(|k| {
            let clock = self.carriers[k].native;
            (0..2).all(|i| {
                (here.uv[k][i] - there.uv[k][i]).abs() <= CLOSE * (clock[i][1] - clock[i][0])
            })
        });
        (same && turn <= TURN && dist(here.point, there.point) <= self.near).then_some(there)
    }

    /// Follow the section from a spot to the first end that it reaches, or
    /// back to its start.
    pub(super) fn follow(
        &self,
        start: Spot,
        from: Option<usize>,
        ends: &mut [End],
        guard: &mut BudgetGuard,
    ) -> Result<Trace> {
        let mut spots = vec![start];
        let mut step = self.stride;
        let mut away = false;
        loop {
            guard.tick()?;
            let here = spots[spots.len() - 1];
            away |= dist(here.point, spots[0].point) > 2. * self.near;
            if spots.len() > POINTS || step < 1e-7 * self.stride {
                return Err(unsupported("A section of two faces could not be followed"));
            }
            let before = |p: V3| {
                let v = sub(p, here.point);
                let s = dot(v, here.along);
                let aside = norm(sub(v, scale(here.along, s)));
                (s > 0. && s <= 1.5 * step && aside <= self.near + 0.15 * step).then_some(s)
            };
            // Until it was away a section cannot end at the node it left.
            let left = from.map(|f| ends[f].hit).filter(|_| !away);
            let mut near: Vec<(f64, usize)> = (ends.iter().enumerate())
                .filter(|(i, e)| !e.used && Some(*i) != from && Some(e.hit) != left)
                .filter_map(|(i, e)| before(e.point).map(|s| (s, i)))
                .collect();
            // On a seam one node has an end on each side: the arriving one counts.
            let leaves = |i: usize| dot(ends[i].into, here.along) > 0.;
            near.sort_by(|a, b| (a.0.total_cmp(&b.0)).then(leaves(a.1).cmp(&leaves(b.1))));
            let mut target = None;
            for (_, i) in near {
                if ends[i].touch {
                    if let Some(there) = Self::arrival(&here, &ends[i]) {
                        target = Some((i, there));
                        break;
                    }
                    continue;
                }
                let there = match self.ahead(&here, ends[i].point)? {
                    None if step < CLOSE * self.stride => self.beside(&here, &ends[i]),
                    there => there,
                };
                if let Some(there) = there.filter(|t| dist(t.point, ends[i].point) <= self.near) {
                    target = Some((i, there));
                    break;
                }
            }
            if let Some((i, there)) = target {
                if dot(ends[i].into, here.along) > 0. {
                    return Err(unsupported(
                        "A section leaves a face where another one should enter it",
                    ));
                }
                // A last step as short as the rounding of the node has no direction.
                while spots.len() > 1
                    && dist(spots[spots.len() - 1].point, there.point) <= CLOSE * self.stride
                {
                    spots.pop();
                }
                spots.push(there);
                ends[i].used = true;
                return Ok(Trace {
                    spots,
                    ends: from.map(|f| [f, i]),
                });
            }
            if from.is_none() && spots.len() > 3 && before(start.point).is_some() {
                let back = self.ahead(&here, start.point)?;
                if back.is_some_and(|b| dist(b.point, start.point) <= 1e-3 * step) {
                    spots.push(start);
                    return Ok(Trace { spots, ends: None });
                }
            }
            let to = add(here.point, scale(here.along, step));
            match self.ahead(&here, to)? {
                Some(next) if dist(next.point, to) <= 0.15 * step => {
                    spots.push(next);
                    step = (1.5 * step).min(self.stride);
                }
                _ => step *= 0.5,
            }
        }
    }

    /// The point of a traced section level with a point near it.
    pub(super) fn beside_trace(&self, trace: &Trace, start: [Uv; 2], p: V3) -> Result<Option<V3>> {
        for w in trace.spots.windows(2) {
            let (v, d) = (sub(p, w[0].point), sub(w[1].point, w[0].point));
            let length = norm(d).max(1e-300);
            let s = dot(v, d) / length;
            let aside = norm(sub(v, scale(d, s / length)));
            if s < 0. || s > length || aside > 0.1 * length {
                continue;
            }
            let along = w[usize::from(w[0].touch)].along;
            if let Some(uv) = Carrier::across(self.carriers, start, p, along)?
                && self.on(trace, uv)?
            {
                return Ok(Some(self.carriers[0].point(uv[0])?));
            }
        }
        Ok(None)
    }

    /// Whether a point of the section belongs to a traced part of it.
    pub(super) fn on(&self, trace: &Trace, uv: [Uv; 2]) -> Result<bool> {
        let p = self.carriers[0].jet(uv[0])?[0];
        for w in trace.spots.windows(2) {
            let (v, d) = (sub(p, w[0].point), sub(w[1].point, w[0].point));
            let length = norm(d);
            let s = dot(v, d) / length.max(1e-300);
            let slack = 0.02 * length;
            let aside = norm(sub(v, scale(d, s / length.max(1e-300))));
            if s < -slack || s > length + slack || aside > 0.1 * length {
                continue;
            }
            // Where both faces have one tangent plane no step leads anywhere, and beside
            // such a place one from afar leads to another section.
            let from = &w[usize::from(w[0].touch)];
            let part = (s / length.max(1e-300)).clamp(0., 1.);
            let start: [Uv; 2] = std::array::from_fn(|k| {
                std::array::from_fn(|i| w[0].uv[k][i] + part * (w[1].uv[k][i] - w[0].uv[k][i]))
            });
            let there = Carrier::across(self.carriers, start, p, from.along)?;
            if let Some([q, _]) = there
                && dist(self.carriers[0].jet(q)?[0], p) <= 1e-6 * length.max(self.near)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The traced part as a curve between two points, with its parameters on
    /// both faces between the given ones.
    pub(super) fn write(
        &self,
        spots: &[Spot],
        ends: [V3; 2],
        uv: [[Uv; 2]; 2],
        tolerance: f64,
        guard: &mut BudgetGuard,
    ) -> Result<(Curve, [Curve; 2])> {
        // The exact section of a plane starts from the rulings of the other.
        let turned = self.carriers[0].is_plane() && !self.carriers[1].is_plane();
        let order = if turned { [1, 0] } else { [0, 1] };
        let every = spots.len().div_ceil(200);
        let last = spots.len() - 1;
        let kept: Vec<Spot> = (spots.iter().enumerate())
            .filter(|(i, _)| *i == last || (i % every == 0 && i + every / 2 <= last))
            .map(|(_, s)| *s)
            .collect();
        let mut clock = vec![0.];
        for w in kept.windows(2) {
            clock.push(clock[clock.len() - 1] + dist(w[0].point, w[1].point));
        }
        let length = clock[clock.len() - 1];
        let points: Vec<Vec<f64>> = kept.iter().map(|s| s.point.to_vec()).collect();
        let closing = kept[kept.len() - 1].along;
        let guide = interpolate_curve_with_end_tangents(&clock, &points, &kept[0].along, &closing)?;
        let mut breaks = vec![0.];
        let mut turn = 0.;
        for (w, t) in kept.windows(2).zip(&clock[1..]) {
            turn += norm(cross(w[0].along, w[1].along)).asin();
            if turn > PIECE && *t < length {
                breaks.push(*t);
                turn = 0.;
            }
        }
        breaks.push(length);
        let at = |t: f64, s: &Spot| Station {
            t,
            uv: order.map(|k| s.uv[k]),
        };
        let (touching, plain): (Vec<_>, Vec<_>) =
            (clock.iter().zip(&kept)).partition(|(_, s)| s.touch);
        let stations = plain.iter().map(|(t, s)| at(**t, s)).collect();
        let touches = (touching.iter())
            .map(|(t, s)| Touch {
                at: at(**t, s),
                point: s.point,
                along: s.along,
            })
            .collect();
        let mut section = Section {
            carriers: order.map(|k| self.carriers[k]),
            old: &guide,
            shift: [[0.; 3]; 2],
            common: [0.; 3],
            stations,
            touches,
        };
        // A node of an imported part may lie off its faces by a part of the tolerance.
        let mut miss = 0f64;
        for (point, uv) in ends.iter().zip(&uv) {
            for (carrier, at) in self.carriers.iter().zip(uv) {
                miss = miss.max(dist(carrier.point(*at)?, *point));
            }
        }
        let slack = (1.5 * miss).clamp(0.2 * tolerance, 0.5 * tolerance);
        let curve = section.curve_over(&breaks, ends, slack, guard)?;
        let mut sides = Vec::new();
        for (side, k) in order.into_iter().enumerate() {
            let mut p = section.pcurve(&curve, side, slack, guard)?;
            let n = p.control_points.len();
            p.control_points[0] = uv[0][k].to_vec();
            p.control_points[n - 1] = uv[1][k].to_vec();
            sides.push(p);
        }
        if turned {
            sides.reverse();
        }
        let [Some(p), Some(q)] = [sides.pop(), sides.pop()] else {
            return Err(unsupported("A section has no parameters"));
        };
        let unit = crate::uv_regions::normalized;
        Ok((unit(curve), [unit(q), unit(p)]))
    }
}

/// The parameters of a curve over [0, 1] that lies on a carrier, from a place
/// near its middle.
pub(super) fn lay(
    carrier: &Carrier,
    curve: &Curve,
    middle: Uv,
    tolerance: f64,
    guard: &mut BudgetGuard,
) -> Result<Curve> {
    const HALF: usize = 32;
    let mut stations = vec![None; 2 * HALF + 1];
    for back in [false, true] {
        let mut uv = middle;
        for i in 0..=HALF {
            let k = if back { HALF - i } else { HALF + i };
            let t = k as f64 / (2 * HALF) as f64;
            uv = carrier.foot(piece_of(curve, t)?, [0.; 3], uv)?[0];
            stations[k] = Some(Station { t, uv: [uv; 2] });
        }
    }
    let section = Section {
        carriers: [carrier; 2],
        old: curve,
        shift: [[0.; 3]; 2],
        common: [0.; 3],
        stations: stations.into_iter().flatten().collect(),
        touches: Vec::new(),
    };
    let pcurve = section.pcurve(curve, 0, tolerance, guard)?;
    Ok(crate::uv_regions::normalized(pcurve))
}
