//! A relief wrapped on a cylindrical wall becomes a part of the body: it stands on the wall or is sunk into it.
//! Both share the outline of the relief, so the wall under it is opened and the relief takes its place.
use super::*;
use crate::cylinder_unwrap::{P2, Roll, Use, bezier, borders, inside, range};
use std::f64::consts::{FRAC_PI_2, TAU};

const CODE: &str = "BREP_WRAP_RELIEF";
/// The outline of the relief stays at least this far from the edges of the wall.
const GAP: f64 = 1e-3;

fn invalid(message: &'static str) -> Error {
    Error::new(CODE, message)
}

fn at(p: &[f64]) -> [f64; 3] {
    [p[0], p[1], p[2]]
}

fn along(p: [f64; 3], d: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| p[i] + d[i] * t)
}

fn middle(knots: &[f64], degree: usize) -> f64 {
    0.5 * (knots[degree] + knots[knots.len() - degree - 1])
}

fn wires(face: &Face<Surface>) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(face.outer).chain(face.holes.iter().copied())
}

/// The material lies inside the cylinder under this face, so the body has a shaft there and not a bore.
pub fn is_shaft(body: &Model, face: usize, roll: &Roll) -> Result<bool> {
    let s = &body.faces[face].surface;
    let (u, v) = (middle(&s.knots_u, s.degree_u), middle(&s.knots_v, s.degree_v));
    let point = |u: f64, v: f64| s.evaluate(u, v).map(|e| at(&e.point));
    let step = |k: &[f64], degree: usize| (k[k.len() - degree - 1] - k[degree]) * 1e-4;
    let (du, dv) = (step(&s.knots_u, s.degree_u), step(&s.knots_v, s.degree_v));
    let less = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|i| a[i] - b[i]);
    let p = point(u, v)?;
    let normal = cross(less(point(u + du, v)?, p), less(point(u, v + dv)?, p));
    let turned = body.shells.iter().flat_map(|s| &s.faces).any(|f| f.face == face && f.reversed);
    let jet = roll.jet(&p, &[0.; 3]);
    let foot = along(roll.point, roll.axis, jet[1]);
    Ok((dot(normal, less(p, foot)) > 0.) != turned)
}

/// A closed loop of edges and its picture on the unrolled cylinder.
struct Ring {
    edges: Vec<(usize, bool)>,
    /// Angles of the starts of the edges on the way around the loop.
    starts: Vec<f64>,
    flat: Vec<Curve>,
    /// The loop goes around the cylinder.
    around: bool,
}

fn ring(model: &Model, edges: Vec<(usize, bool)>, roll: &Roll) -> Result<Ring> {
    let (mut starts, mut flat, mut angle) = (vec![], vec![], None);
    for &(edge, back) in &edges {
        let curve = directed(&model.edges[edge].curve, back)?;
        let mut on = match angle {
            Some(angle) => angle,
            None => roll.jet(&curve.evaluate(curve.domain()[0])?.point, &[0.; 3])[0],
        };
        starts.push(on);
        flat.extend(roll.flatten(&curve, &mut on, &mut 0.)?);
        angle = Some(on);
    }
    let around = angle.zip(starts.first()).is_some_and(|(a, b)| (a - b).abs() > 1.);
    Ok(Ring { edges, starts, flat, around })
}

fn directed(curve: &Curve, back: bool) -> Result<Curve> {
    if back { curve.reverse() } else { Ok(curve.clone()) }
}

fn backwards(edges: &[(usize, bool)]) -> Vec<(usize, bool)> {
    edges.iter().rev().map(|&(e, back)| (e, !back)).collect()
}

impl Ring {
    fn turn(&mut self, turns: f64, radius: f64) {
        self.starts.iter_mut().for_each(|a| *a += turns * TAU);
        let by = turns * TAU * radius;
        self.flat.iter_mut().flat_map(|c| &mut c.control_points).for_each(|p| p[0] += by);
    }

    fn point(&self) -> P2 {
        let p = &self.flat[0].control_points[0];
        [p[0], p[1]]
    }

    fn area(&self) -> f64 {
        let mut sum = 0.;
        for c in &self.flat {
            let n = if c.degree == 1 { 1 } else { 16 };
            let p = |i: usize| c.evaluate(i as f64 / n as f64).map_or([0.; 2], |e| [e.point[0], e.point[1]]);
            sum += (0..n).map(|i| (p(i), p(i + 1))).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>();
        }
        0.5 * sum
    }

    /// Turns the ring by whole turns until it lies inside the outline.
    fn enter(&mut self, outline: &Vec<Curve>, radius: f64) -> bool {
        for turns in [0., 1., -2., 3., -4.] {
            self.turn(turns, radius);
            if inside(&[outline], self.point()) {
                return true;
            }
        }
        self.turn(2., radius);
        false
    }
}

/// Bezier curves of the plane stay further apart than `GAP`.
fn apart(a: &Curve, b: &Curve, shift: f64) -> bool {
    let points = |c: &Curve, by: f64| c.control_points.iter().map(|p| [p[0] + by, p[1]]).collect::<Vec<P2>>();
    let bounds = |c: &[P2]| {
        let axis = |k: usize| c.iter().map(|p| p[k]).fold([f64::INFINITY, f64::NEG_INFINITY], |b, x| [b[0].min(x), b[1].max(x)]);
        [axis(0), axis(1)]
    };
    let size = |b: &[P2; 2]| (b[0][1] - b[0][0]).max(b[1][1] - b[1][0]);
    let halves = |c: &[P2]| {
        let (mut left, mut right, mut row) = (vec![], vec![], c.to_vec());
        while let (Some(first), Some(last)) = (row.first(), row.last()) {
            left.push(*first);
            right.push(*last);
            row = row.windows(2).map(|p| std::array::from_fn(|k| 0.5 * (p[0][k] + p[1][k]))).collect();
        }
        right.reverse();
        [left, right]
    };
    let mut stack = vec![(points(a, shift), points(b, 0.))];
    let mut steps = 0;
    while let Some((a, b)) = stack.pop() {
        let (x, y) = (bounds(&a), bounds(&b));
        if (0..2).any(|k| x[k][0] - y[k][1] > GAP || y[k][0] - x[k][1] > GAP) {
            continue;
        }
        steps += 1;
        if size(&x).max(size(&y)) < GAP || steps > 20_000 {
            return false;
        }
        if size(&x) > size(&y) {
            stack.extend(halves(&a).map(|a| (a, b.clone())));
        } else {
            stack.extend(halves(&b).map(|b| (a.clone(), b)));
        }
    }
    true
}

/// A part of the cylinder as an exact rational surface with its chart on the unit square.
struct Chart {
    start: f64,
    arc: f64,
    arcs: f64,
    radius: f64,
    levels: P2,
}

impl Chart {
    fn new(outline: &Ring, radius: f64) -> Self {
        let [low, high] = range(&outline.flat).map(|x| x / radius);
        let ys = outline.flat.iter().flat_map(|c| &c.control_points).map(|p| p[1]);
        let levels = ys.fold([f64::INFINITY, f64::NEG_INFINITY], |b, y| [b[0].min(y), b[1].max(y)]);
        let arcs = ((high - low) / FRAC_PI_2 - 1e-9).ceil().max(1.);
        Self { start: low, arc: (high - low) / arcs, arcs, radius, levels }
    }

    /// Size of the unit square on the wall.
    fn size(&self) -> P2 {
        [self.radius * self.arc * self.arcs, self.levels[1] - self.levels[0]]
    }

    /// The chart in millimetres from the angle, the height and their derivatives.
    fn map(&self, j: [f64; 4]) -> [f64; 4] {
        let whole = j[0] - self.start;
        let i = (whole / self.arc).floor().clamp(0., self.arcs - 1.);
        let half = 0.5 * (whole - i * self.arc);
        let (a, b) = (half.sin(), (0.5 * self.arc - half).sin());
        let step = self.size()[0] / self.arcs;
        let slope = 0.5 * (0.5 * self.arc).sin() / ((a + b) * (a + b));
        [step * (i + a / (a + b)), j[1] - self.levels[0], step * slope * j[2], j[3]]
    }

    fn surface(&self, roll: &Roll) -> Surface {
        let around = cross(roll.axis, roll.out);
        let count = 2 * self.arcs as usize + 1;
        let (mut control_points, mut weights) = (vec![], vec![]);
        for k in 0..count {
            let (sin, cos) = (self.start + 0.5 * k as f64 * self.arc).sin_cos();
            let weight = if k % 2 == 1 { (0.5 * self.arc).cos() } else { 1. };
            let far = self.radius / weight;
            let foot = along(along(roll.point, roll.out, far * cos), around, far * sin);
            control_points.push(self.levels.map(|z| along(foot, roll.axis, z).to_vec()).to_vec());
            weights.push(vec![weight; 2]);
        }
        let mut knots_u = vec![0.; 3];
        for i in 1..self.arcs as usize {
            knots_u.extend([i as f64 / self.arcs; 2]);
        }
        knots_u.extend([1.; 3]);
        Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u,
            knots_v: vec![0., 0., 1., 1.],
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        }
    }

    /// Picture of an edge on the unit square with the parameter of the edge.
    fn pcurve(&self, roll: &Roll, curve: &Curve, mut angle: f64, fit: f64) -> Result<Curve> {
        let pieces = roll.pieces(curve, &mut angle, &mut 0., fit, &|j| self.map(j))?;
        let [w, h] = self.size();
        let unit = |p: P2| vec![(p[0] / w).clamp(0., 1.), (p[1] / h).clamp(0., 1.)];
        let [start, end] = curve.domain();
        let mut knots = vec![start; 4];
        let mut control_points = vec![unit(pieces[0].1[0])];
        for (i, (part, points)) in pieces.iter().enumerate() {
            control_points.extend(points[1..].iter().map(|&p| unit(p)));
            knots.extend(if i + 1 < pieces.len() { vec![part[1]; 3] } else { vec![end; 4] });
        }
        let straight = pieces.len() == 1 && {
            let p = &pieces[0].1;
            (0..2).all(|k| (1..3).all(|i| (p[i][k] - p[0][k] - (p[3][k] - p[0][k]) * i as f64 / 3.).abs() < 1e-3 * fit))
        };
        if straight {
            let mut line = bezier(&[pieces[0].1[0], pieces[0].1[3]]);
            line.control_points = vec![control_points[0].clone(), control_points[3].clone()];
            line.knots = vec![start, start, end, end];
            return Ok(line);
        }
        let weights = vec![1.; control_points.len()];
        Ok(Curve { degree: 3, knots, control_points, weights, periodic: false })
    }
}

/// Space that a relief takes: a part of a ring around the axis.
struct Room {
    /// Half of its angle and the frame with X in its middle.
    half: f64,
    out: [f64; 3],
    around: [f64; 3],
    levels: P2,
    between: P2,
}

/// Halvings of a curved face before it counts as touched.
const HALVINGS: usize = 7;

impl Room {
    fn new(outline: &Ring, roll: &Roll, between: P2) -> Self {
        let [low, high] = range(&outline.flat).map(|x| x / roll.radius);
        let ys = outline.flat.iter().flat_map(|c| &c.control_points).map(|p| p[1]);
        let levels = ys.fold([f64::INFINITY, f64::NEG_INFINITY], |b, y| [b[0].min(y), b[1].max(y)]);
        let side = cross(roll.axis, roll.out);
        let (sin, cos) = (0.5 * (low + high)).sin_cos();
        let out = std::array::from_fn(|i| cos * roll.out[i] + sin * side[i]);
        Self { half: 0.5 * (high - low), out, around: cross(roll.axis, out), levels, between }
    }

    /// The convex hull of the points stays outside.
    fn clears(&self, points: &[[f64; 3]], roll: &Roll, slack: f64) -> bool {
        let local: Vec<_> = points
            .iter()
            .map(|p| {
                let q = std::array::from_fn(|i| p[i] - roll.point[i]);
                [dot(q, self.out), dot(q, self.around), dot(q, roll.axis)]
            })
            .collect();
        let beyond = |x: f64, y: f64, far: f64| local.iter().all(|p| p[0] * x + p[1] * y > far + slack);
        let (sin, cos) = self.half.sin_cos();
        local.iter().all(|p| p[2] < self.levels[0] - slack)
            || local.iter().all(|p| p[2] > self.levels[1] + slack)
            || local.iter().all(|p| p[0].hypot(p[1]) < self.between[0] - slack)
            || (0..64).map(|i| (f64::from(i) * TAU / 64.).sin_cos()).any(|(s, c)| beyond(c, s, self.between[1]))
            || (self.half < FRAC_PI_2
                && (beyond(-sin, cos, 0.) || beyond(-sin, -cos, 0.) || beyond(-1., 0., -self.between[0] * cos)))
    }

    fn clears_surface(&self, surface: &Surface, roll: &Roll, slack: f64, halvings: usize) -> Result<bool> {
        let points: Vec<_> = surface.control_points.iter().flatten().map(|p| at(p)).collect();
        if self.clears(&points, roll, slack) {
            return Ok(true);
        }
        if halvings == 0 {
            return Ok(false);
        }
        let ends = |k: &[f64], degree: usize| [k[degree], k[k.len() - degree - 1]];
        let (u, v) = (ends(&surface.knots_u, surface.degree_u), ends(&surface.knots_v, surface.degree_v));
        // The longer side is halved.
        let long = |points: &mut dyn Iterator<Item = [[f64; 3]; 2]>| points.map(|p| distance(p[0], p[1])).sum::<f64>();
        let rows = &surface.control_points;
        let along_u = long(&mut rows.windows(2).map(|r| [at(&r[0][0]), at(&r[1][0])]));
        let along_v = long(&mut rows[0].windows(2).map(|r| [at(&r[0]), at(&r[1])]));
        let halves = if along_u > along_v {
            let m = 0.5 * (u[0] + u[1]);
            [[u[0], m, v[0], v[1]], [m, u[1], v[0], v[1]]]
        } else {
            let m = 0.5 * (v[0] + v[1]);
            [[u[0], u[1], v[0], m], [u[0], u[1], m, v[1]]]
        };
        for part in halves {
            if !self.clears_surface(&surface.trim(part)?, roll, slack, halvings - 1)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The caps of the relief that lie on the wall, with their loops.
struct Base {
    face: usize,
    outline: Ring,
    islands: Vec<Ring>,
}

fn bases(relief: &Model, roll: &Roll, between: P2) -> Result<Vec<Base>> {
    let mut out = vec![];
    for (face, f) in relief.faces.iter().enumerate() {
        let s = &f.surface;
        let p = at(&s.evaluate(middle(&s.knots_u, s.degree_u), middle(&s.knots_v, s.degree_v))?.point);
        let far = distance(p, along(roll.point, roll.axis, roll.jet(&p, &[0.; 3])[1]));
        if (far - roll.radius).abs() > 0.25 * (between[1] - between[0]) {
            continue;
        }
        let edges = |w: usize| relief.loops[w].coedges.iter().map(|c| (c.edge, c.reversed)).collect::<Vec<_>>();
        let outline = ring(relief, edges(f.outer), roll)?;
        let mut islands = f.holes.iter().map(|&w| ring(relief, edges(w), roll)).collect::<Result<Vec<_>>>()?;
        if !islands.iter_mut().all(|island| island.enter(&outline.flat, roll.radius)) {
            return Err(invalid("A hole of the relief lies outside its outline"));
        }
        out.push(Base { face, outline, islands });
    }
    Ok(out)
}

/// Faces of one wall that the relief joins, and the edges between them that it leaves alone.
struct Wall {
    faces: Vec<usize>,
    kept: Vec<usize>,
}

fn walls(body: &Model, faces: &[usize], roll: &Roll, bases: &[Base]) -> Result<Vec<Wall>> {
    let edges_of = |f: usize| {
        wires(&body.faces[f]).flat_map(|w| body.loops[w].coedges.iter().map(|c| c.edge)).collect::<Vec<_>>()
    };
    let own: Vec<_> = faces.iter().map(|&f| edges_of(f)).collect();
    let turn = TAU * roll.radius;
    let mut group: Vec<usize> = (0..faces.len()).collect();
    let mut kept = vec![];
    for i in 0..faces.len() {
        for j in 0..=i {
            let shared = own[i].iter().enumerate().filter(|(k, e)| if i == j { own[i][..*k].contains(e) } else { own[j].contains(e) });
            for (_, &edge) in shared {
                let seam = ring(body, vec![(edge, false)], roll)?.flat;
                let rings = bases.iter().flat_map(|b| std::iter::once(&b.outline).chain(&b.islands));
                let free = rings.flat_map(|r| &r.flat).all(|c| {
                    seam.iter().all(|s| [-2., -1., 0., 1., 2.].iter().all(|k| apart(c, s, k * turn)))
                });
                if free {
                    kept.push(edge);
                } else {
                    let (from, to) = (group[i], group[j]);
                    group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
                }
            }
        }
    }
    let mut names = group.clone();
    names.sort_unstable();
    names.dedup();
    let wall = |name| Wall { faces: (0..faces.len()).filter(|&i| group[i] == name).map(|i| faces[i]).collect(), kept: kept.clone() };
    Ok(names.into_iter().map(wall).collect())
}

/// Outline of a wall and its holes on the plane, the outline counterclockwise.
fn unrolled(body: &Model, wall: &Wall, roll: &Roll) -> Result<Vec<Ring>> {
    let edge = |&(w, i): &Use| (body.loops[w].coedges[i].edge, body.loops[w].coedges[i].reversed);
    let build = |kept: &[usize]| -> Result<Vec<Ring>> {
        borders(body, &wall.faces, kept).iter().map(|wire| ring(body, wire.iter().map(edge).collect(), roll)).collect()
    };
    let mut rings = build(&[])?;
    if rings.iter().any(|r| r.around) {
        rings = build(&wall.kept)?;
        if rings.iter().any(|r| r.around) {
            return Err(invalid("The relief crosses every seam of the wall"));
        }
    }
    let width = |r: &Ring| range(&r.flat)[1] - range(&r.flat)[0];
    rings.sort_by(|a, b| width(b).total_cmp(&width(a)));
    if rings.first().is_some_and(|r| r.area() < 0.) {
        rings = rings.iter().map(|r| ring(body, backwards(&r.edges), roll)).collect::<Result<_>>()?;
    }
    let (outline, holes) = rings.split_at_mut(1);
    for hole in holes {
        if !hole.enter(&outline[0].flat, roll.radius) {
            return Err(invalid("A hole of the wall lies outside its outline"));
        }
    }
    Ok(rings)
}

/// A new part of the wall: its loops with the model that owns their edges.
struct Part<'a> {
    chart: Chart,
    rings: Vec<(&'a Model, Ring)>,
}

/// The wall without the bases of the relief. Holes of the relief leave islands of the wall.
fn opened<'a>(body: &'a Model, relief: &'a Model, mut own: Vec<Ring>, mut bases: Vec<Base>, roll: &Roll) -> Result<Vec<Part<'a>>> {
    let radius = roll.radius;
    for base in &mut bases {
        let rings = || own.iter().map(|r| &r.flat).collect::<Vec<_>>();
        let turns = [0., 1., -2., 3., -4.].into_iter().find(|&turns| {
            std::iter::once(&mut base.outline).chain(&mut base.islands).for_each(|r| r.turn(turns, radius));
            inside(&rings(), base.outline.point())
        });
        let clear = |r: &Ring| r.flat.iter().all(|c| own.iter().flat_map(|w| &w.flat).all(|w| apart(c, w, 0.)));
        if turns.is_none() || !std::iter::once(&base.outline).chain(&base.islands).all(clear) {
            return Err(invalid("The relief reaches the edge of the wall"));
        }
    }
    let material: Vec<_> = bases.iter().flat_map(|b| std::iter::once(&b.outline).chain(&b.islands)).map(|r| &r.flat).collect();
    if own[1..].iter().any(|hole| inside(&material, hole.point())) {
        return Err(invalid("The wall has a hole under the relief"));
    }
    drop(material);
    let holes = own.split_off(1);
    let mut parts: Vec<_> = own.into_iter().map(|r| (body, r)).collect();
    let mut openings: Vec<_> = holes.into_iter().map(|r| (body, r)).collect();
    for base in bases {
        openings.push((relief, base.outline));
        parts.extend(base.islands.into_iter().map(|r| (relief, r)));
    }
    let areas: Vec<f64> = parts.iter().map(|p| p.1.area().abs()).collect();
    let mut inner: Vec<Vec<(&Model, Ring)>> = parts.iter().map(|_| vec![]).collect();
    for opening in openings {
        let holds = |i: &usize| *i == 0 || inside(&[&parts[*i].1.flat], opening.1.point());
        let owner = (0..parts.len()).filter(holds).min_by(|&a, &b| areas[a].total_cmp(&areas[b])).unwrap_or(0);
        inner[owner].push(opening);
    }
    // Loops of the relief are walked the other way by the wall.
    let other = |(model, r): (&'a Model, Ring)| -> Result<(&'a Model, Ring)> {
        if !std::ptr::eq(model, relief) {
            return Ok((model, r));
        }
        let mut turned = ring(model, backwards(&r.edges), roll)?;
        let turns = ((range(&r.flat)[0] - range(&turned.flat)[0]) / (TAU * radius)).round();
        turned.turn(turns, radius);
        Ok((model, turned))
    };
    let mut out = vec![];
    for (outline, holes) in parts.into_iter().zip(inner) {
        let chart = Chart::new(&outline.1, radius);
        let rings = std::iter::once(outline).chain(holes).map(other).collect::<Result<_>>()?;
        out.push(Part { chart, rings });
    }
    Ok(out)
}

/// Joins a relief from `wrap_profile` with the wall made of `faces`, all of one cylinder. The relief lies between two
/// distances from the axis, one of them the radius of the wall; on the side of the material it is cut out.
pub fn join_relief(body: &Model, faces: &[usize], roll: &Roll, relief: &Model, between: P2) -> Result<Model> {
    let first = *faces.first().ok_or_else(|| invalid("The body has no wall for the relief"))?;
    let shaft = is_shaft(body, first, roll)?;
    let outside = between[1] > roll.radius + 0.5 * (between[1] - between[0]);
    let cut = shaft != outside;
    let slack = body.tolerance_mm.max(relief.tolerance_mm) * 4.;
    let mut bases = bases(relief, roll, between)?;
    if bases.is_empty() {
        return Err(invalid("The relief does not stand on the wall"));
    }
    for base in &bases {
        let room = Room::new(&base.outline, roll, between);
        for (i, face) in body.faces.iter().enumerate().filter(|(i, _)| !faces.contains(i)) {
            let clear = if is_flat(&face.surface) {
                let hull: Vec<_> = boundary(body, face.outer).flat_map(|e| &e.curve.control_points).map(|p| at(p)).collect();
                room.clears(&hull, roll, slack)
            } else {
                room.clears_surface(&body.faces[i].surface, roll, slack, HALVINGS)?
            };
            if !clear {
                return Err(invalid("The relief meets another face of the body"));
            }
        }
    }
    let mut dropped = vec![false; body.faces.len()];
    let mut parts = vec![];
    for wall in walls(body, faces, roll, &bases)? {
        let own = unrolled(body, &wall, roll)?;
        let rings: Vec<_> = own.iter().map(|r| &r.flat).collect();
        let turns = [-2., -1., 0., 1., 2.].map(|k| k * TAU * roll.radius);
        let here = |b: &Base| turns.iter().any(|by| inside(&rings, [b.outline.point()[0] + by, b.outline.point()[1]]));
        let (mine, rest): (Vec<_>, Vec<_>) = bases.into_iter().partition(here);
        bases = rest;
        if mine.is_empty() {
            continue;
        }
        wall.faces.iter().for_each(|&f| dropped[f] = true);
        parts.extend(opened(body, relief, own, mine, roll)?);
    }
    if !bases.is_empty() {
        return Err(invalid("The relief reaches the edge of the wall"));
    }
    let mut owners = body.shells.iter().enumerate().filter(|(_, s)| s.faces.iter().any(|u| dropped[u.face]));
    let shell = match (owners.next(), owners.next()) {
        (Some((index, _)), None) => index,
        _ => return Err(invalid("The wall does not lie in one shell")),
    };
    let (mut out, _) = without(body, &dropped);
    out.tolerance_mm = body.tolerance_mm.max(relief.tolerance_mm);
    let fit = (0.1 * out.tolerance_mm).clamp(1e-9, 1e-6);
    for Part { chart, rings } in parts {
        let mut own = vec![];
        for (model, ring) in rings {
            let mut coedges = vec![];
            for (&(edge, back), &start) in ring.edges.iter().zip(&ring.starts) {
                let pcurve = chart.pcurve(roll, &directed(&model.edges[edge].curve, back)?, start, fit)?;
                let (edge, same) = join_edge(&mut out, model, edge, slack)?;
                coedges.push(Coedge::new(edge, back == same, pcurve));
            }
            out.loops.push(Loop { coedges });
            own.push(out.loops.len() - 1);
        }
        out.faces.push(Face { surface: chart.surface(roll), outer: own[0], holes: own[1..].to_vec() });
        out.shells[shell].faces.push(FaceUse { face: out.faces.len() - 1, reversed: !shaft });
    }
    let caps = self::bases(relief, roll, between)?;
    for face_use in relief.shells.iter().flat_map(|s| &s.faces).filter(|u| caps.iter().all(|c| c.face != u.face)) {
        let face = &relief.faces[face_use.face];
        let mut own = vec![];
        for wire in wires(face) {
            let mut coedges = vec![];
            for coedge in &relief.loops[wire].coedges {
                let (edge, same) = join_edge(&mut out, relief, coedge.edge, slack)?;
                coedges.push(Coedge::new(edge, coedge.reversed == same, coedge.pcurve.clone()));
            }
            out.loops.push(Loop { coedges });
            own.push(out.loops.len() - 1);
        }
        out.faces.push(Face { surface: face.surface.clone(), outer: own[0], holes: own[1..].to_vec() });
        out.shells[shell].faces.push(FaceUse { face: out.faces.len() - 1, reversed: face_use.reversed != cut });
    }
    let uses = edge_uses(&out);
    if out.edges.iter().zip(&uses).any(|(edge, &count)| !edge.degenerate && count != 2) {
        return Err(invalid("The relief does not close the wall"));
    }
    finish(Model(out, TopologyIds::default()), &[body, relief])
}

#[cfg(test)]
#[path = "../../tests/cylinder_relief.rs"]
mod tests;
