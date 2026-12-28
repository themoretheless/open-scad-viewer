//! Faces that continue each other in one plane after a Boolean become one
//! face, and the straight edges that met at the ends of their seams become one
//! edge. Seams that a solid had before the operation stay.
use crate::features::direct_edit::replace::project_parameter;
use crate::features::direct_edit::{add, cross, dist, dot, mul as scale, norm, sub};
use crate::imprint_assembly::face_reversed;
use crate::retained_uv_boolean::compact_edges;
use crate::{Coedge, Edge, Face, Loop, Model, Result};
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use std::collections::{BTreeMap, BTreeSet};

pub(super) type V3 = [f64; 3];

/// The largest number of faces of one plane that are joined.
pub(super) const MOST: usize = 64;

/// The plane of a face: unit normal out of the solid and the place along it.
#[derive(Clone, Copy)]
struct Level {
    normal: V3,
    at: f64,
}

pub(super) fn unit(v: V3) -> Option<V3> {
    let length = norm(v);
    (length.is_finite() && length > 0.).then(|| scale(v, 1. / length))
}

pub(super) fn wires(face: &Face) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(face.outer).chain(face.holes.iter().copied())
}

pub(super) fn xyz(p: &[f64]) -> V3 {
    [p[0], p[1], p[2]]
}

/// The faces of every edge and the seams: edges between two faces of one plane.
struct Plan {
    levels: Vec<Option<Level>>,
    owners: Vec<Vec<usize>>,
    seams: Vec<usize>,
}

impl Plan {
    fn new(model: &Model) -> Self {
        let levels: Vec<_> = (0..model.faces.len()).map(|f| level(model, f)).collect();
        let mut owners = vec![Vec::new(); model.edges.len()];
        for (f, face) in model.faces.iter().enumerate() {
            for c in wires(face).flat_map(|w| &model.loops[w].coedges) {
                owners[c.edge].push(f);
            }
        }
        let one = |f: usize, g: usize| match (levels[f], levels[g]) {
            (Some(a), Some(b)) => {
                dot(a.normal, b.normal) > 0. && on(model, g, a) && on(model, f, b)
            }
            _ => false,
        };
        let seams = (0..owners.len())
            .filter(|&e| matches!(owners[e][..], [f, g] if f != g && one(f, g)))
            .collect();
        Self {
            levels,
            owners,
            seams,
        }
    }
}

fn level(model: &Model, face: usize) -> Option<Level> {
    let surface = &model.faces[face].surface;
    if surface.degree_u != 1
        || surface.degree_v != 1
        || surface.control_points.len() != 2
        || surface.control_points[0].len() != 2
    {
        return None;
    }
    let p = |i: usize, j: usize| xyz(&surface.control_points[i][j]);
    let normal = unit(cross(sub(p(1, 0), p(0, 0)), sub(p(0, 1), p(0, 0))))?;
    let normal = if face_reversed(model, face) {
        scale(normal, -1.)
    } else {
        normal
    };
    let at = dot(normal, p(0, 0));
    let flat = (dot(normal, p(1, 1)) - at).abs() <= 1e-3 * model.tolerance_mm;
    flat.then_some(Level { normal, at })
}

fn middle(curve: &Curve) -> Result<V3> {
    let [a, b] = curve.domain();
    Ok(xyz(&curve.evaluate(0.5 * (a + b))?.point))
}

/// The result of an operation on two solids with such faces joined; none when
/// there is nothing to join.
pub(crate) fn joined(model: &Model, sources: [&Model; 2]) -> Result<Option<Model>> {
    let plan = Plan::new(model);
    if plan.seams.is_empty() {
        return Ok(None);
    }
    let old: Vec<&Curve> = (sources.iter())
        .flat_map(|m| Plan::new(m).seams.into_iter().map(|e| &m.edges[e].curve))
        .collect();
    let mut kept = BTreeSet::new();
    let mut next = vec![Vec::new(); model.faces.len()];
    for &e in &plan.seams {
        let at = middle(&model.edges[e].curve)?;
        let mut own = false;
        for curve in &old {
            let t = project_parameter(curve, at)?;
            own |= dist(xyz(&curve.evaluate(t)?.point), at) <= 8. * model.tolerance_mm;
        }
        if own {
            kept.insert(e);
        } else if let [f, g] = plan.owners[e][..] {
            next[f].push(g);
            next[g].push(f);
        }
    }
    let Plan { levels, owners, .. } = plan;
    let mut out = model.clone();
    let mut gone = BTreeSet::new();
    let mut ends = BTreeSet::new();
    let mut seen = vec![false; model.faces.len()];
    for first in 0..model.faces.len() {
        if seen[first] {
            continue;
        }
        seen[first] = true;
        let mut group = vec![first];
        let mut i = 0;
        while i < group.len() {
            for &g in &next[group[i]] {
                if !std::mem::replace(&mut seen[g], true) {
                    group.push(g);
                }
            }
            i += 1;
        }
        let own_seam = (kept.iter()).any(|&e| owners[e].iter().all(|f| group.contains(f)));
        if group.len() < 2 || group.len() > MOST || own_seam {
            continue;
        }
        let Some(level) = levels[first] else { continue };
        if !group.iter().all(|&g| on(model, g, level)) {
            continue;
        }
        if let Some(seams) = join(&mut out, &group, level, &owners)? {
            gone.extend(group[1..].iter().copied());
            ends.extend(seams.iter().flat_map(|&e| model.edges[e].vertices));
        }
    }
    if gone.is_empty() {
        return Ok(None);
    }
    remove(&mut out, &gone);
    for v in ends {
        straighten(&mut out, v)?;
    }
    compact_edges(&mut out)?;
    out.inherit_topology_ids(&[model]);
    out.validate()?;
    Ok(Some(out))
}

/// Whether the boundary of a face lies in a plane as well as in its own.
fn on(model: &Model, face: usize, level: Level) -> bool {
    let near = 0.1 * model.tolerance_mm;
    wires(&model.faces[face])
        .flat_map(|w| &model.loops[w].coedges)
        .flat_map(|c| &model.edges[c.edge].curve.control_points)
        .all(|p| (dot(level.normal, xyz(p)) - level.at).abs() <= near)
}

/// Write the common face in the place of the first one; its seams.
fn join(
    model: &mut Model,
    group: &[usize],
    level: Level,
    owners: &[Vec<usize>],
) -> Result<Option<Vec<usize>>> {
    let inner = |e: usize| owners[e].iter().filter(|f| group.contains(f)).count() == 2;
    let mut rim: Vec<(usize, bool)> = Vec::new();
    let mut seams = BTreeSet::new();
    for &f in group {
        let turned = face_reversed(model, f);
        for c in wires(&model.faces[f]).flat_map(|w| &model.loops[w].coedges) {
            if model.edges[c.edge].degenerate {
                return Ok(None);
            }
            if inner(c.edge) {
                seams.insert(c.edge);
            } else {
                rim.push((c.edge, c.reversed ^ turned));
            }
        }
    }
    // One way to go on from every corner of the rim.
    let mut from = BTreeMap::new();
    for &(e, back) in &rim {
        let start = model.edges[e].vertices[usize::from(back)];
        if from.insert(start, (e, back)).is_some() {
            return Ok(None);
        }
    }
    let Some(frame) = Frame::around(model, &rim, level) else {
        return Ok(None);
    };
    let mut outer = Vec::new();
    let mut holes = Vec::new();
    while let Some((start, mut at)) = from.pop_first() {
        let mut wire = Vec::new();
        let mut area = 0.;
        loop {
            let (e, back) = at;
            let edge = &model.edges[e];
            let pcurve = frame.write(&edge.curve, back)?;
            area += swept(&pcurve)?;
            wire.push(Coedge::new(e, back, pcurve));
            let end = edge.vertices[usize::from(!back)];
            if end == start {
                break;
            }
            let Some(following) = from.remove(&end) else {
                return Ok(None);
            };
            at = following;
        }
        if area > 0. {
            outer.push(wire);
        } else {
            holes.push(wire);
        }
    }
    let [outer] = <[_; 1]>::try_from(outer).unwrap_or_default();
    if outer.is_empty() {
        return Ok(None);
    }
    let first = model.loops.len();
    model.loops.push(Loop { coedges: outer });
    (model.loops).extend(holes.into_iter().map(|coedges| Loop { coedges }));
    model.faces[group[0]] = Face {
        surface: frame.surface(),
        outer: first,
        holes: (first + 1..model.loops.len()).collect(),
    };
    for user in model.shells.iter_mut().flat_map(|s| &mut s.faces) {
        if user.face == group[0] {
            user.reversed = false;
        }
    }
    Ok(Some(seams.into_iter().collect()))
}

/// A rectangle of the plane with parameters from zero to one.
struct Frame {
    origin: V3,
    axes: [V3; 2],
}

impl Frame {
    fn around(model: &Model, rim: &[(usize, bool)], level: Level) -> Option<Self> {
        let edge = &model.edges[rim.first()?.0];
        let [a, b] = edge.vertices.map(|v| model.vertices[v].point);
        // Along the first edge when it is straight, else along an axis.
        let mut lead = [0.; 3];
        let least = (0..3).min_by(|&i, &j| {
            let size = |k: usize| level.normal[k].abs();
            size(i).total_cmp(&size(j))
        })?;
        lead[least] = 1.;
        if edge.curve.degree == 1 && a != b {
            lead = sub(b, a);
        }
        let u = unit(sub(lead, scale(level.normal, dot(lead, level.normal))))?;
        let v = cross(level.normal, u);
        let mut range = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for p in rim
            .iter()
            .flat_map(|r| &model.edges[r.0].curve.control_points)
        {
            for (range, axis) in range.iter_mut().zip([u, v]) {
                let x = dot(axis, xyz(p));
                *range = [range[0].min(x), range[1].max(x)];
            }
        }
        let [[u0, u1], [v0, v1]] = range;
        if u1 <= u0 || v1 <= v0 {
            return None;
        }
        let across = add(scale(u, u0), scale(v, v0));
        Some(Self {
            // Adding zero turns a negative zero into a plain one.
            origin: add(across, scale(level.normal, level.at)).map(|x| x + 0.),
            axes: [scale(u, u1 - u0), scale(v, v1 - v0)].map(|a| a.map(|x| x + 0.)),
        })
    }

    fn write(&self, curve: &Curve, back: bool) -> Result<Curve> {
        let mut out = curve.clone();
        for p in &mut out.control_points {
            let d = sub(xyz(p), self.origin);
            // The ends of the rectangle are met but for rounding.
            let on = |axis: V3| (dot(d, axis) / dot(axis, axis)).clamp(0., 1.);
            *p = self.axes.map(on).to_vec();
        }
        if back { out.reverse() } else { Ok(out) }
    }

    fn surface(&self) -> Surface {
        let [u, v] = self.axes;
        let [o, a, b] = [self.origin, add(self.origin, v), add(self.origin, u)];
        let line = vec![0., 0., 1., 1.];
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: line.clone(),
            knots_v: line,
            control_points: vec![
                vec![o.to_vec(), a.to_vec()],
                vec![b.to_vec(), add(b, v).to_vec()],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        }
    }
}

/// Twice the area that a curve sweeps about the corner of the rectangle.
pub(super) fn swept(curve: &Curve) -> Result<f64> {
    let [a, b] = curve.domain();
    let steps = if curve.degree == 1 && curve.control_points.len() == 2 {
        1
    } else {
        16 * curve.control_points.len()
    };
    let mut last = curve.evaluate(a)?.point;
    let mut sum = 0.;
    for k in 1..=steps {
        let t = if k == steps {
            b
        } else {
            a + (b - a) * k as f64 / steps as f64
        };
        let p = curve.evaluate(t)?.point;
        sum += last[0] * p[1] - last[1] * p[0];
        last = p;
    }
    Ok(sum)
}

/// Take joined faces out of the model.
pub(super) fn remove(model: &mut Model, gone: &BTreeSet<usize>) {
    let mut new = vec![0; model.faces.len()];
    let mut loops = Vec::new();
    let mut faces = Vec::new();
    for (f, mut face) in std::mem::take(&mut model.faces).into_iter().enumerate() {
        if gone.contains(&f) {
            continue;
        }
        for w in std::iter::once(&mut face.outer).chain(&mut face.holes) {
            loops.push(model.loops[*w].clone());
            *w = loops.len() - 1;
        }
        new[f] = faces.len();
        faces.push(face);
    }
    model.faces = faces;
    model.loops = loops;
    for shell in &mut model.shells {
        shell.faces.retain(|u| !gone.contains(&u.face));
        for user in &mut shell.faces {
            user.face = new[user.face];
        }
    }
}

fn line(ends: [Vec<f64>; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: ends.to_vec(),
        weights: vec![1.; 2],
        periodic: false,
    }
}

fn straight(curve: &Curve) -> bool {
    curve.degree == 1
        && curve.control_points.len() == 2
        && !curve.periodic
        && curve.weights[0] == curve.weights[1]
}

/// The two edges of a corner where no other edge comes.
pub(super) fn corners(model: &Model, corner: usize) -> Option<[usize; 2]> {
    let used: BTreeSet<usize> = (model.loops.iter())
        .flat_map(|l| l.coedges.iter().map(|c| c.edge))
        .filter(|&e| model.edges[e].vertices.contains(&corner))
        .collect();
    used.into_iter().collect::<Vec<_>>().try_into().ok()
}

/// Join the two straight edges that go on through a corner of no other edge.
/// The second one keeps no use.
pub(super) fn straighten(model: &mut Model, corner: usize) -> Result<()> {
    let Some([one, two]) = corners(model, corner) else {
        return Ok(());
    };
    let far = |e: usize| {
        let [a, b] = model.edges[e].vertices;
        if a == corner { b } else { a }
    };
    let (a, b) = (far(one), far(two));
    let [pa, pb, p] = [a, b, corner].map(|v| model.vertices[v].point);
    let along = sub(pb, pa);
    let length = norm(along);
    let plain = [one, two].map(|e| {
        let edge = &model.edges[e];
        straight(&edge.curve) && !edge.degenerate && edge.vertices[0] != edge.vertices[1]
    });
    if plain != [true; 2]
        || a == b
        || norm(cross(along, sub(p, pa))) > 1e-3 * model.tolerance_mm * length
        || dot(along, sub(p, pa)) <= 0.
        || dot(along, sub(pb, p)) <= 0.
    {
        return Ok(());
    }
    let mut loops = Vec::new();
    for (w, wire) in model.loops.iter().enumerate() {
        let uses: Vec<usize> = (0..wire.coedges.len())
            .filter(|&i| wire.coedges[i].edge == one || wire.coedges[i].edge == two)
            .collect();
        if uses.is_empty() {
            continue;
        }
        let n = wire.coedges.len();
        // The use that comes to the corner and the one that leaves it.
        let Some(&i) = uses.iter().find(|&&i| {
            let c = &wire.coedges[i];
            model.edges[c.edge].vertices[usize::from(!c.reversed)] == corner
        }) else {
            return Ok(());
        };
        let j = (i + 1) % n;
        if uses.len() != 2 || !uses.contains(&j) {
            return Ok(());
        }
        let (come, go) = (&wire.coedges[i], &wire.coedges[j]);
        if !straight(&come.pcurve) || !straight(&go.pcurve) {
            return Ok(());
        }
        let ends = [&come.pcurve.control_points[0], &go.pcurve.control_points[1]];
        let whole = Coedge::new(one, come.edge != one, line(ends.map(Clone::clone)));
        let coedges = (0..n)
            .filter(|&k| k != j)
            .map(|k| {
                if k == i {
                    whole.clone()
                } else {
                    wire.coedges[k].clone()
                }
            })
            .collect();
        loops.push((w, Loop { coedges }));
    }
    for (w, wire) in loops {
        model.loops[w] = wire;
    }
    model.edges[one] = Edge {
        vertices: [a, b],
        curve: line([pa.to_vec(), pb.to_vec()]),
        ..model.edges[one].clone()
    };
    Ok(())
}
