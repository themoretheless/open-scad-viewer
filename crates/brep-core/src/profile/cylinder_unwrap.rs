//! The outline of a cylindrical wall of a body rolled out on a plane: the inverse of `cylinder_wrap`.
//! Lengths along the axis and around it are kept; the wall may consist of any number of faces of one cylinder.
use crate::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// The cylinder with its flat frame: `out` points from the axis to the line where the sheet touches the wall.
pub struct Roll {
    pub point: [f64; 3],
    pub axis: [f64; 3],
    pub out: [f64; 3],
    pub radius: f64,
}

pub struct UnwrappedWall {
    /// The outline and the holes; X runs around the cylinder from the line of contact, Y along the axis.
    pub loops: Vec<Vec<Curve>>,
    /// Largest distance found between the flat curves and the rolled out edges.
    pub error: f64,
}

/// Allowed distance between a flat curve and the rolled out edge.
const FIT: f64 = 1e-6;

pub(crate) type P2 = [f64; 2];
pub(crate) type Use = (usize, usize);
/// A cubic piece of a curve over a part of its parameters.
pub(crate) type Piece = ([f64; 2], [P2; 4]);

fn refused(message: impl Into<String>) -> Error {
    Error::new("BREP_UNWRAP_REFUSED", message)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}

impl Roll {
    /// Angle from the line of contact, height, and their derivatives.
    pub(crate) fn jet(&self, p: &[f64], d: &[f64]) -> [f64; 4] {
        let around = cross(self.axis, self.out);
        let q = std::array::from_fn(|i| p[i] - self.point[i]);
        let d = [d[0], d[1], d[2]];
        let (x, y) = (dot(q, self.out), dot(q, around));
        let turn = (x * dot(d, around) - y * dot(d, self.out)) / (x * x + y * y);
        [y.atan2(x), dot(q, self.axis), turn, dot(d, self.axis)]
    }

    /// Flat pieces of an edge. The angle goes on from `*angle`, so an edge may pass any generator.
    pub(crate) fn flatten(&self, curve: &Curve, angle: &mut f64, error: &mut f64) -> Result<Vec<Curve>> {
        let r = self.radius;
        let pieces = self.pieces(curve, angle, error, FIT, &|j| [r * j[0], j[1], r * j[2], j[3]])?;
        let (first, last) = (pieces[0].1[0], pieces[pieces.len() - 1].1[3]);
        let chord = [last[0] - first[0], last[1] - first[1]];
        let length = chord[0].hypot(chord[1]);
        let straight = |p: &P2| ((p[0] - first[0]) * chord[1] - (p[1] - first[1]) * chord[0]).abs() <= FIT * length;
        if pieces.iter().flat_map(|p| &p.1).all(straight) {
            return Ok(vec![line(first, last)]);
        }
        Ok(pieces.iter().map(|p| bezier(&p.1)).collect())
    }

    /// Cubic pieces of an edge on a chart of the cylinder. The chart takes the angle, the height and their derivatives.
    pub(crate) fn pieces(
        &self,
        curve: &Curve,
        angle: &mut f64,
        error: &mut f64,
        fit: f64,
        chart: &dyn Fn([f64; 4]) -> [f64; 4],
    ) -> Result<Vec<Piece>> {
        let [start, end] = curve.domain();
        let mut knots: Vec<f64> = curve.knots.iter().copied().filter(|t| (start..=end).contains(t)).collect();
        knots.dedup();
        let at = |t: f64| -> Result<[f64; 4]> {
            let e = curve.evaluate(t)?;
            Ok(self.jet(&e.point, &e.d1.ok_or_else(|| refused("An edge of the wall has no direction"))?))
        };
        let near = |a: f64, b: f64| a + (b - a + PI).rem_euclid(TAU) - PI;
        let mut out: Vec<Piece> = Vec::new();
        let whole = end - start;
        // As few pieces as the edge allows: a refused piece is split at its middle knot, then in halves.
        let mut stack = vec![[start, end]];
        while let Some([a, b]) = stack.pop() {
            // One-sided derivatives at the knots.
            let inside = (b - a) * 1e-12;
            let (mut p, mut q) = (at(a + inside)?, at(b - inside)?);
            p[0] = near(*angle, p[0]);
            let mut on = p[0];
            let mut seen = Vec::new();
            for t in [0.2, 0.35, 0.5, 0.65, 0.8] {
                let g = at(a + (b - a) * t)?;
                on = near(on, g[0]);
                let g = chart([on, g[1], 0., 0.]);
                seen.push((t, [g[0], g[1]]));
            }
            q[0] = near(on, q[0]);
            let end = q[0];
            (p, q) = (chart(p), chart(q));
            let h = (b - a) / 3.;
            let [p0, p3] = [[p[0], p[1]], [q[0], q[1]]];
            let bezier = [p0, [p0[0] + h * p[2], p0[1] + h * p[3]], [p3[0] - h * q[2], p3[1] - h * q[3]], p3];
            let mut worst: f64 = 0.;
            for (t, g) in seen {
                let s = 1. - t;
                let w = [s * s * s, 3. * s * s * t, 3. * s * t * t, t * t * t];
                let f: P2 = std::array::from_fn(|k| (0..4).map(|i| w[i] * bezier[i][k]).sum());
                worst = worst.max((f[0] - g[0]).hypot(f[1] - g[1]));
            }
            if worst > fit {
                if b - a < 1e-9 * whole {
                    return Err(refused("An edge of the wall is too sharp to be rolled out"));
                }
                let own: Vec<f64> = knots.iter().copied().filter(|t| a < *t && *t < b).collect();
                let middle = own.get(own.len() / 2).copied().unwrap_or(0.5 * (a + b));
                stack.extend([[middle, b], [a, middle]]);
                continue;
            }
            *error = error.max(worst);
            *angle = end;
            out.push(([a, b], bezier));
        }
        Ok(out)
    }
}

pub(crate) fn bezier(points: &[P2]) -> Curve {
    let n = points.len();
    Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; n],
        periodic: false,
    }
}

fn line(a: P2, b: P2) -> Curve {
    bezier(&[a, b])
}

/// Segments that go on along one line become one segment, across the start of the loop too.
fn join_lines(wire: &mut Vec<Curve>) {
    let mut i = 0;
    let mut same = 0;
    while same < wire.len() && wire.len() > 2 {
        let j = (i + 1) % wire.len();
        let (a, b) = (&wire[i], &wire[j]);
        let [p, q, r] = [&a.control_points[0], &b.control_points[0], &b.control_points[b.degree]].map(|p| [p[0], p[1]]);
        let [d, e] = [[q[0] - p[0], q[1] - p[1]], [r[0] - q[0], r[1] - q[1]]];
        let off = (d[0] * e[1] - d[1] * e[0]).abs();
        let on = d[0] * e[0] + d[1] * e[1] > 0. && off <= FIT * d[0].hypot(d[1]).min(e[0].hypot(e[1]));
        if a.degree == 1 && b.degree == 1 && on {
            wire[i] = line(p, r);
            wire.remove(j);
            i -= usize::from(j < i);
            same = 0;
        } else {
            i = j;
            same += 1;
        }
    }
}

fn ends(wire: &[Curve]) -> [P2; 2] {
    let first = &wire[0].control_points[0];
    let last = &wire[wire.len() - 1];
    let last = &last.control_points[last.degree];
    [[first[0], first[1]], [last[0], last[1]]]
}

pub(crate) fn range(wire: &[Curve]) -> P2 {
    let xs = wire.iter().flat_map(|c| &c.control_points).map(|p| p[0]);
    xs.fold([f64::INFINITY, f64::NEG_INFINITY], |b, x| [b[0].min(x), b[1].max(x)])
}

fn shift(wire: &mut [Curve], by: f64) {
    wire.iter_mut().flat_map(|c| &mut c.control_points).for_each(|p| p[0] += by);
}

/// Even-odd test against the outlines; the curves are followed closely enough for the middle of a facet.
pub(crate) fn inside(wires: &[&Vec<Curve>], at: P2) -> bool {
    let mut odd = false;
    for wire in wires {
        for c in *wire {
            let n = if c.degree == 1 { 1 } else { 16 };
            let p = |i: usize| c.evaluate(i as f64 / n as f64).map_or(at, |e| [e.point[0], e.point[1]]);
            for i in 0..n {
                let (a, b) = (p(i), p(i + 1));
                if (a[1] > at[1]) != (b[1] > at[1]) && a[0] + (at[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > at[0] {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// Borders of the union of `faces`: a common edge goes away unless it is in `kept`.
pub(crate) fn borders(model: &Model, faces: &[usize], kept: &[usize]) -> Vec<Vec<Use>> {
    let mut uses: HashMap<usize, Vec<Use>> = HashMap::new();
    let wires: Vec<usize> = faces
        .iter()
        .flat_map(|&f| std::iter::once(model.faces[f].outer).chain(model.faces[f].holes.iter().copied()))
        .collect();
    for &w in &wires {
        for (i, c) in model.loops[w].coedges.iter().enumerate() {
            uses.entry(c.edge).or_default().push((w, i));
        }
    }
    let twin = |(w, i): Use| {
        let edge = model.loops[w].coedges[i].edge;
        let both = &uses[&edge];
        (both.len() == 2 && !kept.contains(&edge)).then(|| both[usize::from(both[0] == (w, i))])
    };
    let next = |(w, i): Use| (w, (i + 1) % model.loops[w].coedges.len());
    let mut done = std::collections::HashSet::new();
    let mut out = Vec::new();
    for &w in &wires {
        for i in 0..model.loops[w].coedges.len() {
            let mut at = (w, i);
            if twin(at).is_some() || done.contains(&at) {
                continue;
            }
            let mut wire = Vec::new();
            while done.insert(at) {
                wire.push(at);
                at = next(at);
                while let Some(other) = twin(at) {
                    at = next(other);
                }
            }
            out.push(wire);
        }
    }
    out
}

/// Rolls out the wall that holds the point `seen` of the given faces of one cylinder.
pub fn unwrap_wall(model: &Model, roll: &Roll, faces: &[usize], seen: [f64; 3]) -> Result<UnwrappedWall> {
    let turn = TAU * roll.radius;
    let mut error = 0.;
    let mut flat = |wire: &[Use]| -> Result<Vec<Curve>> {
        let mut out = Vec::new();
        let mut angle = None;
        for &(w, i) in wire {
            let c = &model.loops[w].coedges[i];
            let curve = &model.edges[c.edge].curve;
            let curve = if c.reversed { curve.reverse()? } else { curve.clone() };
            let first = curve.evaluate(curve.domain()[0])?;
            let mut at = angle.unwrap_or_else(|| roll.jet(&first.point, &[0.; 3])[0]);
            out.extend(roll.flatten(&curve, &mut at, &mut error)?);
            angle = Some(at);
        }
        // Neighbours share their end exactly.
        for i in 1..out.len() {
            let end = out[i - 1].control_points[out[i - 1].degree].clone();
            out[i].control_points[0] = end;
        }
        Ok(out)
    };
    let around = |wire: &[Curve]| {
        let [a, b] = ends(wire);
        ((b[0] - a[0]) / turn).round()
    };
    // Faces that touch along an edge belong to one wall.
    let mut group: Vec<usize> = (0..faces.len()).collect();
    let edges: Vec<Vec<usize>> = faces
        .iter()
        .map(|&f| {
            let wires = std::iter::once(model.faces[f].outer).chain(model.faces[f].holes.iter().copied());
            wires.flat_map(|w| model.loops[w].coedges.iter().map(|c| c.edge)).collect()
        })
        .collect();
    for i in 0..faces.len() {
        for j in 0..i {
            if group[i] != group[j] && edges[i].iter().any(|e| edges[j].contains(e)) {
                let (from, to) = (group[i], group[j]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }
    let mark = roll.jet(&seen, &[0.; 3]);
    let mark = [roll.radius * mark[0], mark[1]];
    let mut names = group.clone();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let wall: Vec<usize> = (0..faces.len()).filter(|&i| group[i] == name).map(|i| faces[i]).collect();
        let mut loops = borders(model, &wall, &[]).iter().map(|w| flat(w)).collect::<Result<Vec<_>>>()?;
        if loops.iter().any(|w| around(w) != 0.) {
            // The wall goes all the way around: it is cut along a generator that some faces share.
            let mut cuts: Vec<(f64, f64, Vec<usize>)> = Vec::new();
            let own: Vec<usize> = (0..faces.len()).filter(|&i| group[i] == name).flat_map(|i| edges[i].clone()).collect();
            for &e in own.iter().filter(|e| own.iter().filter(|x| x == e).count() == 2) {
                let edge = &model.edges[e];
                let [a, b] = edge.vertices.map(|v| roll.jet(&model.vertices[v].point, &[0.; 3]));
                if (roll.radius * (a[0] - b[0]).sin()).abs() > FIT || (a[0] - b[0]).cos() < 0. {
                    continue;
                }
                let mut one = 0.;
                if flat_edge(roll, &edge.curve, &mut one)?.len() != 1 {
                    continue;
                }
                let long = (a[1] - b[1]).abs();
                let same = |at: f64| (at - a[0]).cos() > 0. && (at - a[0]).sin().abs() * roll.radius < FIT;
                match cuts.iter_mut().find(|c| same(c.0)) {
                    Some(cut) if !cut.2.contains(&e) => {
                        cut.1 += long;
                        cut.2.push(e);
                    }
                    Some(_) => {}
                    None => cuts.push((a[0], long, vec![e])),
                }
            }
            // A cut that meets a hole is shorter; of the longest ones the farthest from the line of contact.
            let longest = cuts.iter().map(|c| c.1).fold(0., f64::max);
            cuts.retain(|c| c.1 > longest - 1e-3);
            cuts.sort_by(|a, b| a.0.cos().total_cmp(&b.0.cos()));
            let cut = cuts.first().ok_or_else(|| refused("The wall goes all the way around and has no straight seam to cut it"))?;
            loops = borders(model, &wall, &cut.2).iter().map(|w| flat(w)).collect::<Result<Vec<_>>>()?;
            if loops.iter().any(|w| around(w) != 0.) {
                return Err(refused("One straight cut does not open the wall"));
            }
        }
        for wire in &mut loops {
            let [first, last] = ends(wire);
            if (first[0] - last[0]).hypot(first[1] - last[1]) > 1e-3 {
                return Err(refused("The edges of the wall do not form closed loops"));
            }
            let end = wire.len() - 1;
            let k = wire[end].degree;
            wire[end].control_points[k] = first.to_vec();
            join_lines(wire);
        }
        // The outline is the widest loop. It lies around the line of contact, the holes inside it.
        let width = |w: &Vec<Curve>| range(w)[1] - range(w)[0];
        loops.sort_by(|a, b| width(b).total_cmp(&width(a)));
        let place = |x: f64| -(x / turn).round() * turn;
        let [low, high] = range(&loops[0]);
        let by = place(0.5 * (low + high));
        shift(&mut loops[0], by);
        let (outline, holes) = loops.split_at_mut(1);
        for hole in holes {
            for by in [place(range(hole)[0]), turn, -2. * turn] {
                shift(hole, by);
                let c = &hole[0];
                let p = c.evaluate(0.5)?.point;
                if inside(&[&outline[0]], [p[0], p[1]]) {
                    break;
                }
            }
        }
        let wires: Vec<_> = loops.iter().collect();
        let x = mark[0] + place(mark[0]);
        if [x - turn, x, x + turn].iter().any(|&x| inside(&wires, [x, mark[1]])) {
            return Ok(UnwrappedWall { loops, error });
        }
    }
    Err(refused("The selected point is outside the wall"))
}

fn flat_edge(roll: &Roll, curve: &Curve, error: &mut f64) -> Result<Vec<Curve>> {
    let first = curve.evaluate(curve.domain()[0])?;
    let mut angle = roll.jet(&first.point, &[0.; 3])[0];
    roll.flatten(curve, &mut angle, error)
}
