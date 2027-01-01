//! Analytic STEP PCURVEs represent supports, not unit parameter intervals.
//! Part 42 §4.5.50 gives the pcurve the sense of curve_3d. Edge and loop
//! orientation are separate. The unused extension of a LINE has no end.
use super::*;
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Use {
    /// Endpoints in the sense of the underlying curve_3d.
    pub points: [[f64; 3]; 2],
    pub line: bool,
    pub ellipse: Option<usize>,
    pub circle: bool,
    pub reversed: bool,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn endpoint(origin: &[f64], direction: &[f64], p: [f64; 2]) -> Result<([f64; 2], f64)> {
    let v = [p[0] - origin[0], p[1] - origin[1]];
    let t = dot(&v, direction) / dot(direction, direction);
    let uv = [origin[0] + t * direction[0], origin[1] + t * direction[1]];
    if !t.is_finite()
        || !uv.iter().all(|v| v.is_finite())
        || (uv[0] - p[0]).hypot(uv[1] - p[1]) > 1e-7
    {
        return Err(refuse("PCURVE LINE misses a retained edge endpoint"));
    }
    Ok((uv, t))
}

impl Use {
    /// Bound an unbounded parameter line by the actual incident vertices
    /// on the named support. Do not cache these per-edge limits as part
    /// of the reusable DEFINITIONAL_REPRESENTATION.
    pub(super) fn bound(
        self,
        builder: &DirectBuilder<'_>,
        sid: usize,
        cid: usize,
        pc: &Curve,
    ) -> Result<Option<Curve>> {
        if !self.line && !self.circle {
            return Ok(None);
        }
        let curves = components(builder.entities, cid)?;
        let surfaces = components(builder.entities, sid)?;
        let ([(kind, args)], [(ty, surface)]) = (curves.as_slice(), surfaces.as_slice()) else {
            return Ok(None);
        };
        let (kind, ty) = (*kind, *ty);
        let segment = kind == "B_SPLINE_CURVE_WITH_KNOTS"
            && self.line
            && pc.degree == 1
            && pc.control_points.len() == 2
            && pc.weights[0] == pc.weights[1];
        if !matches!(
            ty,
            "PLANE"
                | "CYLINDRICAL_SURFACE"
                | "CONICAL_SURFACE"
                | "TOROIDAL_SURFACE"
                | "SPHERICAL_SURFACE"
        ) || !(segment || kind == "LINE" || kind == "CIRCLE" && ty == "PLANE" && self.circle)
        {
            return Ok(None);
        }
        let scale = builder.scale;
        let (o, x, y) = axis2(
            builder.entities,
            one_ref(&surface[1], "Surface placement")?,
            3,
            scale,
        )?;
        let delta = self
            .points
            .map(|point| std::array::from_fn::<_, 3, _>(|i| point[i] - o[i]));
        let planar = delta.map(|v| [dot(&x, &v), dot(&y, &v)]);
        if kind == "CIRCLE" {
            let arc = angular_edges::arc(builder.entities, cid, scale, planar, pc)?;
            return Ok(Some(if self.reversed { arc.reverse()? } else { arc }));
        }
        let p = &pc.control_points[0];
        let d = if segment {
            [
                pc.control_points[1][0] - p[0],
                pc.control_points[1][1] - p[1],
            ]
        } else {
            let direction = vector(
                builder.entities,
                one_ref(&args[2], "Parameter LINE direction")?,
                2,
                1.,
            )?;
            [direction[0] * scale, direction[1] * scale]
        };
        let z = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let height = delta.map(|v| dot(&z, &v));
        let (a, b) = if ty == "PLANE" && self.line {
            let [a, b] = planar;
            let (start, t0) = endpoint(p, &d, a)?;
            let (end, t1) = endpoint(p, &d, b)?;
            if t0 >= t1 {
                return Err(refuse("PCURVE LINE opposes curve_3d"));
            }
            (start, end)
        } else if matches!(ty, "CYLINDRICAL_SURFACE" | "CONICAL_SURFACE") && self.line && d[0] == 0.
        {
            let [lo, hi] = height;
            if (hi - lo) * d[1] <= 0. {
                return Err(refuse("STEP generator pcurve has the wrong sense"));
            }
            let u = angular_edges::shore(p[0]);
            ([u, lo], [u, hi])
        } else if matches!(ty, "TOROIDAL_SURFACE" | "SPHERICAL_SURFACE")
            && self.circle
            && d[0] == 0.
        {
            let u = angular_edges::shore(p[0]);
            let [a, b] = if self.points[0] == self.points[1] && ty == "TOROIDAL_SURFACE" {
                if d[1] > 0. { [0., TAU] } else { [TAU, 0.] }
            } else {
                let major = if ty == "TOROIDAL_SURFACE" {
                    number(&surface[2], "Torus major radius")? * scale
                } else {
                    0.
                };
                let q =
                    std::array::from_fn(|i| [planar[i][0].hypot(planar[i][1]) - major, height[i]]);
                angular_edges::meridian(q, ty == "SPHERICAL_SURFACE", d[1] > 0.)?
            };
            ([u, a], [u, b])
        } else if ty != "PLANE" && self.circle && d[1] == 0. {
            let v = if ty == "TOROIDAL_SURFACE" {
                angular_edges::shore(p[1])
            } else {
                p[1]
            };
            let [a, b] = if self.points[0] == self.points[1] {
                if d[0] > 0. { [0., TAU] } else { [TAU, 0.] }
            } else {
                angular_edges::interval(planar, d[0] > 0.)?
            };
            ([a, v], [b, v])
        } else {
            return Ok(None);
        };
        if segment {
            for uv in [a, b] {
                let (_, t) = endpoint(p, &d, uv)?;
                if !(-1e-9..=1. + 1e-9).contains(&t) {
                    return Err(refuse("Finite PCURVE support ends before the edge vertex"));
                }
            }
        }
        let mut path = vec![a.to_vec(), b.to_vec()];
        if self.reversed {
            path.reverse();
        }
        Ok(Some(Curve::from_polyline(path)?))
    }
}

pub(super) fn uv(c: &Coedge, end: bool) -> Result<[f64; 2]> {
    let t = c.pcurve.domain()[usize::from(end)];
    c.pcurve.evaluate(t)?.point[..]
        .try_into()
        .map_err(|_| refuse("Expected a 2D STEP pcurve"))
}

/// Each oriented seam can keep its own pcurve or use the reverse of
/// its opposite mate. Test both ends against all incident choices before
/// changing anything, since a torus can have two interleaved seam pairs.
pub(super) fn orient_seams(wire: &mut [Coedge], tips: &[usize]) -> Result<()> {
    let n = wire.len();
    let mut by_edge = BTreeMap::new();
    for (i, c) in wire.iter().enumerate() {
        by_edge.entry(c.edge).or_insert_with(Vec::new).push(i);
    }
    let mut mate = (0..n).collect::<Vec<_>>();
    for uses in by_edge.values() {
        if let &[a, b] = uses.as_slice()
            && wire[a].reversed != wire[b].reversed
        {
            mate[a] = b;
            mate[b] = a;
        }
    }
    if mate.iter().enumerate().all(|(i, &j)| i == j) {
        return Ok(());
    }
    let ends = wire
        .iter()
        .map(|c| Ok([uv(c, false)?, uv(c, true)?]))
        .collect::<Result<Vec<_>>>()?;
    let path = |i: usize, swap: bool| {
        if swap && mate[i] != i {
            let [a, b] = ends[mate[i]];
            [b, a]
        } else {
            ends[i]
        }
    };
    let joins = |i: usize, a: bool, b: bool| {
        let p = path(i, a)[1];
        let q = path((i + 1) % n, b)[0];
        if tips.contains(&i) {
            p[1] == q[1] && p[0] != q[0]
        } else {
            (p[0] - q[0]).hypot(p[1] - q[1]) <= 1e-7
        }
    };
    if (0..n).all(|i| joins(i, false, false)) {
        return Ok(());
    }
    // Propagate restrictions from the poles, corners and ordinary
    // trims along both sides of a segmented seam. One pass cannot
    // disambiguate its middle segments. A pair loses at most two
    // choices, so the queue and the number of tests stay linear.
    let mut choices = mate
        .iter()
        .enumerate()
        .map(|(i, &j)| [true, i != j])
        .collect::<Vec<_>>();
    let mut todo = (0..n)
        .filter(|&i| i < mate[i])
        .collect::<std::collections::VecDeque<_>>();
    while let Some(i) = todo.pop_front() {
        let j = mate[i];
        let compatible = |choice: bool| {
            [i, j].into_iter().all(|k| {
                let prev = (k + n - 1) % n;
                let next = (k + 1) % n;
                let allows = |other: usize, bit: bool| {
                    choices[other][bit as usize] && ((other != i && other != j) || bit == choice)
                };
                [false, true]
                    .into_iter()
                    .any(|bit| allows(prev, bit) && joins(prev, bit, choice))
                    && [false, true]
                        .into_iter()
                        .any(|bit| allows(next, bit) && joins(k, choice, bit))
            })
        };
        let allowed = [
            choices[i][0] && compatible(false),
            choices[i][1] && compatible(true),
        ];
        if allowed == [false, false] {
            return Err(refuse("STEP seam has no continuous lifted UV traversal"));
        }
        if choices[i] != allowed {
            choices[i] = allowed;
            choices[j] = allowed;
            for adjacent in [(i + n - 1) % n, (j + n - 1) % n, (i + 1) % n, (j + 1) % n] {
                if mate[adjacent] != adjacent {
                    todo.push_back(adjacent.min(mate[adjacent]));
                }
            }
        }
    }
    if choices.contains(&[true, true]) {
        return Err(refuse(
            "STEP seam has no unique continuous lifted UV traversal",
        ));
    }
    let swap = choices.into_iter().map(|a| a[1]).collect::<Vec<_>>();
    if !(0..n).all(|i| joins(i, swap[i], swap[(i + 1) % n])) {
        return Err(refuse("STEP seam assignments disagree across the chart"));
    }
    for (i, &j) in mate.iter().enumerate() {
        if i < j && swap[i] {
            let reverse = wire[i].pcurve.reverse()?;
            wire[i].pcurve = wire[j].pcurve.reverse()?;
            wire[j].pcurve = reverse;
        }
    }
    Ok(())
}

/// Whether a loop ends a whole period away from its start on a closed chart.
fn wraps_chart(wire: &Loop, surface: &Surface) -> bool {
    let mut travel = [0.; 2];
    for coedge in &wire.coedges {
        let points = &coedge.pcurve.control_points;
        if let (Some(a), Some(b)) = (points.first(), points.last()) {
            travel[0] += b[0] - a[0];
            travel[1] += b[1] - a[1];
        }
    }
    let period = |knots: &[f64], degree: usize| knots[knots.len() - degree - 1] - knots[degree];
    surface.closed_u() && travel[0].abs() > period(&surface.knots_u, surface.degree_u) / 2.
        || surface.closed_v() && travel[1].abs() > period(&surface.knots_v, surface.degree_v) / 2.
}

type Range = ([f64; 2], [f64; 2]);

/// The ring whose sampled extent strictly contains the control hulls of all the others.
fn enclosing_ring(rings: &[Vec<Curve>]) -> Result<Option<usize>> {
    let grow = |(lo, hi): Range, p: &[f64]| -> Range {
        ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
    };
    let empty = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let hull = |ring: &Vec<Curve>| ring.iter().flat_map(|c| &c.control_points).fold(empty, |r, p| grow(r, p));
    let hulls = rings.iter().map(hull).collect::<Vec<_>>();
    for (i, ring) in rings.iter().enumerate() {
        let mut reached = empty;
        for curve in ring {
            let [a, b] = curve.domain();
            for step in 0..=32 {
                reached = grow(reached, &curve.evaluate((a + (b - a) * f64::from(step) / 32.).min(b))?.point);
            }
        }
        let holds = |(lo, hi): &Range| (0..2).all(|k| reached.0[k] < lo[k] && hi[k] < reached.1[k]);
        if hulls.iter().enumerate().all(|(j, hull)| j == i || holds(hull)) {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// Whether a loop that closes within the chart leaves its face outside.
pub(super) fn runs_clockwise(wire: &Loop, surface: &Surface) -> Result<bool> {
    const STATIONS: usize = 16;
    if !weld::is_continuous(&wire.coedges, surface) {
        return Ok(false);
    }
    let mut ring = Vec::with_capacity(STATIONS * wire.coedges.len());
    for coedge in &wire.coedges {
        let [a, b] = coedge.pcurve.domain();
        for i in 0..STATIONS {
            let p = coedge.pcurve.evaluate(a + (b - a) * i as f64 / STATIONS as f64)?.point;
            ring.push([p[0], p[1]]);
        }
    }
    let spans = [
        surface.knots_u[surface.control_points.len()] - surface.knots_u[surface.degree_u],
        surface.knots_v[surface.control_points[0].len()] - surface.knots_v[surface.degree_v],
    ];
    // A loop around the whole chart does not close in it.
    let end = uv(&wire.coedges[wire.coedges.len() - 1], true)?;
    if (0..2).any(|k| (ring[0][k] - end[k]).abs() > 0.5 * spans[k]) {
        return Ok(false);
    }
    let twice: f64 = (0..ring.len())
        .map(|i| {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            (p[0] - ring[0][0]) * (q[1] - ring[0][1]) - (p[1] - ring[0][1]) * (q[0] - ring[0][0])
        })
        .sum();
    Ok(twice < -1e-9 * spans[0] * spans[1])
}

/// The hole that really surrounds the loop named FACE_OUTER_BOUND, if the names are swapped.
pub(super) fn misnamed_outer(wires: &[Loop], named: usize, holes: &[usize], surface: &Surface) -> Result<Option<usize>> {
    if surface.closed_u() || surface.closed_v() || surface.periodic_u || surface.periodic_v {
        return Ok(None);
    }
    let rings = std::iter::once(&named)
        .chain(holes)
        .map(|&i| wires[i].coedges.iter().map(|c| c.pcurve.clone()).collect())
        .collect::<Vec<Vec<_>>>();
    Ok(enclosing_ring(&rings)?.and_then(|ring| ring.checked_sub(1)))
}

/// FACE_OUTER_BOUND is optional. For ordinary bounded charts with multiple
/// unnamed loops use a full Jordan/nesting certificate, never list order.
pub(super) fn implicit_outer(
    wires: &[Loop],
    loops: &mut Vec<usize>,
    same_sense: bool,
    surface: &Surface,
) -> Result<usize> {
    if let [only] = loops.as_slice() {
        let only = *only;
        loops.clear();
        return Ok(only);
    }
    // Two loops around a closed chart bound a band: neither holds the other in UV, and the
    // model accepts either one as the first when their windings cancel.
    let wraps = loops
        .iter()
        .enumerate()
        .filter_map(|(at, &i)| wraps_chart(&wires[i], surface).then_some(at))
        .collect::<Vec<_>>();
    if let [first, _] = wraps.as_slice() {
        return Ok(loops.remove(*first));
    }
    let rings = loops
        .iter()
        .map(|&i| {
            let mut ring = wires[i]
                .coedges
                .iter()
                .map(|c| c.pcurve.clone())
                .collect::<Vec<_>>();
            if !same_sense {
                ring.reverse();
                for c in &mut ring {
                    *c = c.reverse()?;
                }
            }
            Ok(ring)
        })
        .collect::<Result<Vec<_>>>()?;
    let proof = match brep_core::profile_certificate::certify(&rings, 1e-9) {
        Ok(proof) => proof,
        // The exact certificate has a budget. Only one ring of a valid face can hold the
        // others, so a ring that strictly spans every other one is the exterior.
        Err(e) => {
            return match enclosing_ring(&rings)? {
                Some(i) => Ok(loops.remove(i)),
                None => Err(refuse(format!(
                    "Unnamed STEP face boundaries require a complete UV nesting proof: {}",
                    e.message
                ))),
            };
        }
    };
    let mut outer = None;
    for (i, &depth) in proof.nesting_depth.iter().enumerate() {
        match depth {
            0 if outer.is_none() => outer = Some(i),
            1 => {}
            _ => return Err(refuse("Expected a single exterior and disjoint STEP holes")),
        }
    }
    let pos = outer.ok_or_else(|| refuse("Missing exterior STEP loop"))?;
    Ok(loops.remove(pos))
}

/// Historical viewer exports used traversal-oriented parameter curves and
/// omitted PARAMETRIC_REPRESENTATION_CONTEXT. Keep that format readable.
pub(super) fn loop_clock(
    entities: &BTreeMap<usize, Entity>,
    rep: usize,
    pc: Curve,
) -> Result<Curve> {
    let (_, args) = call(entities, rep)?;
    let context = components(
        entities,
        one_ref(&args[2], "PCURVE representation context")?,
    )?;
    if component(&context, "PARAMETRIC_REPRESENTATION_CONTEXT").is_none() {
        return Ok(pc);
    }
    if name(args) == Some(crate::step_v3_export::pcurve::NEGATED_PARAMETER) {
        return crate::step_v3_export::pcurve::negate_parameter(&pc);
    }
    pc.reverse()
}
