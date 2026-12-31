//! Faces of one cylinder, cone, sphere or torus that continue each other after a Boolean
//! become one face. The seams along the generators of the first solid stay, those of the
//! second one and the rings between the two go, and the arcs that met at their
//! ends become one arc. Whatever does not fit is left as it was.
use super::plane_seams::{MOST, V3, corners, remove, straighten, swept, unit, wires, xyz};
use crate::features::direct_edit::{add, cross, dot, mul as scale, norm, sub};
use crate::imprint_assembly::face_reversed;
use crate::retained_uv_boolean::compact_edges;
use crate::{Coedge, Face, Loop, Model, Result};
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, certify_primitive, recognize_analytic_surface,
};
use nurbs_core::curve::Curve;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};

mod arcs;
mod carrier;
mod chart;
mod square;
use carrier::{Reach, Round, Sector};

/// The most surfaces looked at in one result.
const LOOKS: usize = 512;
/// The widest part of a carrier that becomes one face when the whole does not.
const WIDE: f64 = 0.75 * PI;
/// The most poles of a surface that is looked at.
const POLES: usize = 256;

/// Uses of every edge: face and pcurve.
type Uses<'a> = Vec<Vec<(usize, &'a Curve)>>;

fn uses(model: &Model) -> Uses<'_> {
    let mut out = vec![Vec::new(); model.edges.len()];
    for (f, face) in model.faces.iter().enumerate() {
        for c in wires(face).flat_map(|w| &model.loops[w].coedges) {
            out[c.edge].push((f, &c.pcurve));
        }
    }
    out
}

fn flat(model: &Model, face: usize) -> bool {
    let s = &model.faces[face].surface;
    s.degree_u == 1 && s.degree_v == 1
}

/// The two faces of an edge when they go on into each other in its middle.
fn smooth(model: &Model, e: usize, uses: &Uses) -> Option<[usize; 2]> {
    let [(f, p), (g, q)] = uses[e][..] else {
        return None;
    };
    if model.edges[e].degenerate || flat(model, f) || flat(model, g) {
        return None;
    }
    let normal = |face: usize, curve: &Curve| {
        let [a, b] = curve.domain();
        let at = curve.evaluate(0.5 * (a + b)).ok()?.point;
        let surface = &model.faces[face].surface;
        let jet = surface.evaluate_across_seam(at[0], at[1]).ok()?;
        let (du, dv) = jet.first_derivatives()?;
        let n = unit(cross(du, dv))?;
        let turned = face_reversed(model, face);
        Some(if turned { scale(n, -1.) } else { n })
    };
    (dot(normal(f, p)?, normal(g, q)?) > 1. - 1e-6).then_some([f, g])
}

/// Ends of the seams that stay between two faces of one plane. A ring that goes on from
/// there runs around the solid with them.
fn flat_seams(model: &Model, uses: &Uses) -> BTreeSet<usize> {
    let level = |f: usize| {
        let net = &model.faces[f].surface.control_points;
        let (o, u) = (xyz(&net[0][0]), xyz(&net[net.len() - 1][0]));
        let v = xyz(&net[0][net[0].len() - 1]);
        let n = unit(cross(sub(u, o), sub(v, o)))?;
        Some(if face_reversed(model, f) {
            scale(n, -1.)
        } else {
            n
        })
    };
    let mut out = BTreeSet::new();
    for (e, both) in uses.iter().enumerate() {
        if let [(f, _), (g, _)] = both[..]
            && flat(model, f)
            && flat(model, g)
            && let (Some(n), Some(m)) = (level(f), level(g))
            && dot(n, m) > 1. - 1e-6
        {
            out.extend(model.edges[e].vertices);
        }
    }
    out
}

/// Three places of a curve: the ends and the middle.
fn places(curve: &Curve) -> Result<[V3; 3]> {
    let [a, b] = curve.domain();
    let at = |t: f64| -> Result<V3> { Ok(xyz(&curve.evaluate(t)?.point)) };
    Ok([at(a)?, at(0.5 * (a + b))?, at(b)?])
}

/// The seams of a solid along a carrier: angles of its generators and other curves.
fn seams<'a>(model: &'a Model, uses: &Uses, round: &Round, near: f64) -> Result<Seams<'a>> {
    let mut out = Seams::default();
    for (e, edge) in model.edges.iter().enumerate() {
        let poles = &edge.curve.control_points;
        // The poles of a line lie on the carrier, those of an arc touch it at the ends.
        let ends = [&poles[0], &poles[poles.len() - 1]];
        if ends.iter().any(|p| round.miss(xyz(p)) > near) || smooth(model, e, uses).is_none() {
            continue;
        }
        let at = places(&edge.curve)?;
        if at.iter().any(|&p| round.miss(p) > near) {
            continue;
        }
        match round.generator(at, near) {
            Some(angle) => out.angles.push(angle),
            None => out.others.push(&edge.curve),
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Seams<'a> {
    angles: Vec<f64>,
    others: Vec<&'a Curve>,
}

/// Whether the poles run along straight lines one way, as on a cylinder and a cone.
/// Most free surfaces are told apart by this alone.
fn ruled(net: &[Vec<Vec<f64>>], near: f64) -> bool {
    let (rows, columns) = (net.len(), net[0].len());
    let straight = |at: &dyn Fn(usize) -> V3, count: usize| {
        let (a, b) = (at(0), at(count - 1));
        let long = norm(sub(b, a));
        (1..count - 1).all(|i| norm(cross(sub(at(i), a), sub(b, a))) <= near * long)
    };
    rows * columns <= POLES
        && ((0..rows).all(|i| straight(&|j| xyz(&net[i][j]), columns))
            || (0..columns).all(|j| straight(&|i| xyz(&net[i][j]), rows)))
}

/// Smooth edges in groups of faces where something is new: a group whose seams all
/// come from one source as they are has nothing to join.
fn changed(
    model: &Model,
    smooth: Vec<(usize, [usize; 2])>,
    sources: [&Model; 2],
) -> Vec<(usize, [usize; 2])> {
    let old: [BTreeSet<square::Bits>; 2] =
        sources.map(|m| m.edges.iter().map(|e| square::bits(&e.curve)).collect());
    let mut owner: Vec<usize> = (0..model.faces.len()).collect();
    fn root(owner: &mut [usize], mut i: usize) -> usize {
        while owner[i] != i {
            owner[i] = owner[owner[i]];
            i = owner[i];
        }
        i
    }
    for (_, [f, g]) in &smooth {
        let (f, g) = (root(&mut owner, *f), root(&mut owner, *g));
        owner[f] = g;
    }
    let mut same = vec![[true; 2]; model.faces.len()];
    for (e, [f, _]) in &smooth {
        let at = root(&mut owner, *f);
        let key = square::bits(&model.edges[*e].curve);
        for side in 0..2 {
            same[at][side] &= old[side].contains(&key);
        }
    }
    (smooth.into_iter())
        .filter(|(_, [f, _])| same[root(&mut owner, *f)] == [false; 2])
        .collect()
}

/// Whether a net may be a patch of a sphere or a torus: arcs both ways.
fn arched(surface: &nurbs_core::surface::Surface) -> bool {
    let (net, w) = (&surface.control_points, &surface.weights);
    surface.degree_u == 2
        && surface.degree_v == 2
        && net.len() * net[0].len() <= POLES
        && w.iter().any(|row| row[0] != w[0][0])
        && w[0].iter().any(|x| *x != w[0][0])
}

/// The carrier of a face with the side of the material.
fn carrier(model: &Model, face: usize, near: f64) -> Option<Round> {
    let surface = &model.faces[face].surface;
    if !ruled(&surface.control_points, near) && !arched(surface) {
        return None;
    }
    let found = recognize_analytic_surface(surface, near).ok()??;
    Round::new(&found.primitive, surface).filter(|r| r.miss_side(surface).is_some())
}

/// The result of an operation on two solids with such faces joined; none when
/// there is nothing to join.
pub(crate) fn joined(model: &Model, sources: [&Model; 2]) -> Result<Option<Model>> {
    let smooth = inner_edges(model);
    let joined = join_across(model, changed(model, smooth, sources), sources, FRAC_PI_2)?;
    Ok(joined.map(|(out, _)| out))
}

/// A model with the new place of every face of the given one.
pub(crate) type Joined = (Model, Vec<usize>);

/// Joins what goes on into each other among some faces. Arcs of a sharp corner may become
/// wider than a quarter.
pub(crate) fn joined_among(model: &Model, faces: &BTreeSet<usize>) -> Result<Option<Joined>> {
    let none = Model::empty(model.tolerance_mm)?;
    let smooth = (inner_edges(model).into_iter())
        .filter(|(_, both)| both.iter().all(|f| faces.contains(f)))
        .collect();
    join_across(model, smooth, [&none; 2], 0.95 * PI)
}

/// Edges between two faces that go on into each other, with these faces.
fn inner_edges(model: &Model) -> Vec<(usize, [usize; 2])> {
    let all = uses(model);
    (0..model.edges.len())
        .filter_map(|e| Some((e, smooth(model, e, &all)?)))
        .filter(|(_, [f, g])| f != g)
        .collect()
}

fn join_across(
    model: &Model,
    smooth: Vec<(usize, [usize; 2])>,
    sources: [&Model; 2],
    widest: f64,
) -> Result<Option<Joined>> {
    let near = 0.1 * model.tolerance_mm;
    let all = uses(model);
    if smooth.is_empty() {
        return Ok(None);
    }
    let old = sources.map(uses);
    let around = flat_seams(model, &all);
    // One entry for every carrier: the carrier, the seams of the sources and its faces.
    let mut known: Vec<(Round, AnalyticPrimitive, [Seams; 2])> = Vec::new();
    let mut place: BTreeMap<usize, Option<(usize, bool)>> = BTreeMap::new();
    let mut looks = 0;
    let mut kept = BTreeSet::new();
    let mut next = vec![Vec::new(); model.faces.len()];
    for &(e, pair) in &smooth {
        for f in pair {
            if place.contains_key(&f) {
                continue;
            }
            let surface = &model.faces[f].surface;
            let mut found = None;
            for (k, (round, primitive, _)) in known.iter().enumerate() {
                if !round.near(surface, near) {
                    continue;
                }
                looks += 1;
                let far = certify_primitive(surface, primitive).ok().flatten();
                if far.is_some_and(|d| d <= near) {
                    found = round.miss_side(surface).map(|out| (k, out));
                    break;
                }
            }
            if found.is_none()
                && looks < LOOKS
                && let Some(round) = carrier(model, f, near)
            {
                let seams = [
                    seams(sources[0], &old[0], &round, near)?,
                    seams(sources[1], &old[1], &round, near)?,
                ];
                let out = round.miss_side(surface);
                looks += 1;
                known.push((round, round.primitive, seams));
                found = out.map(|out| (known.len() - 1, out));
            }
            let turned = face_reversed(model, f);
            place.insert(f, found.map(|(k, out)| (k, out ^ turned)));
        }
        let [Some(f), Some(g)] = pair.map(|f| place[&f]) else {
            continue;
        };
        if f != g {
            continue;
        }
        let (round, _, seams) = &known[f.0];
        let at = places(&model.edges[e].curve)?;
        let own = match round.generator(at, near) {
            // Two whole quarters are the way a cylinder is written here.
            Some(_) if pair.iter().all(|&f| quarter(model, f, round)) => true,
            Some(angle) => (seams.iter())
                .find(|s| !s.angles.is_empty())
                .is_some_and(|s| {
                    s.angles
                        .iter()
                        .any(|&a| round.same_line(a, angle, at[1], near))
                }),
            None => {
                let mut own = (model.edges[e].vertices.iter()).any(|v| around.contains(v));
                for curve in seams.iter().flat_map(|s| &s.others) {
                    own |= arcs::passes(curve, at[1], 8. * model.tolerance_mm)?;
                }
                own
            }
        };
        if own {
            kept.insert(e);
        } else {
            next[pair[0]].push(pair[1]);
            next[pair[1]].push(pair[0]);
        }
    }
    let mut out = model.clone();
    let mut gone = BTreeSet::new();
    let mut ends = BTreeSet::new();
    let mut firsts = Vec::new();
    let mut place_of: Vec<usize> = (0..model.faces.len()).collect();
    let mut seen = vec![false; model.faces.len()];
    for first in 0..model.faces.len() {
        if next[first].is_empty() || std::mem::replace(&mut seen[first], true) {
            continue;
        }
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
        let Some(Some((k, outward))) = place.get(&first) else {
            continue;
        };
        if group.len() > MOST {
            continue;
        }
        let round = &known[*k].0;
        let whole = !kept.iter().any(|&e| owned(&all, e, &group));
        let done = if whole {
            join(&mut out, &group, round, *outward, &all).unwrap_or(None)
        } else {
            None
        };
        let done = match done {
            Some(seams) => vec![(group, seams)],
            None => {
                let mut done = Vec::new();
                for part in parts(model, &group, round, &kept, &all).unwrap_or_default() {
                    if let Ok(Some(seams)) = join(&mut out, &part, round, *outward, &all) {
                        done.push((part, seams));
                    }
                }
                done
            }
        };
        for (group, seams) in done {
            firsts.push(group[0]);
            for &f in &group {
                place_of[f] = group[0];
            }
            gone.extend(group[1..].iter().copied());
            ends.extend(seams.iter().flat_map(|&e| model.edges[e].vertices));
        }
    }
    if gone.is_empty() {
        return Ok(None);
    }
    remove(&mut out, &gone);
    for v in ends {
        // A corner that cannot go stays.
        let _ = straighten(&mut out, v);
        let _ = arcs::bend(&mut out, v, widest);
    }
    let old = model.edges.iter().map(|e| square::bits(&e.curve)).collect();
    for f in firsts {
        let f = f - gone.range(..f).count();
        let _ = square::square(&mut out, f, &old);
    }
    compact_edges(&mut out)?;
    out.inherit_topology_ids(&[model]);
    out.validate()?;
    for f in &mut place_of {
        *f -= gone.range(..*f).count();
    }
    Ok(Some((out, place_of)))
}

/// Whether an edge lies between two faces of a group.
fn owned(uses: &Uses, e: usize, group: &[usize]) -> bool {
    uses[e].iter().all(|(f, _)| group.contains(f))
}

/// The angles and the places along the side of a face on a carrier.
fn turn(model: &Model, face: usize, round: &Round) -> Result<Reach> {
    let mut range: Option<Reach> = None;
    for c in wires(&model.faces[face]).flat_map(|w| &model.loops[w].coedges) {
        for p in places(&model.edges[c.edge].curve)? {
            range = Some(round.wider(p, range));
        }
    }
    Ok(range.unwrap_or_default())
}

fn quarter(model: &Model, face: usize, round: &Round) -> bool {
    turn(model, face, round).is_ok_and(|[[a, b], _]| b - a > FRAC_PI_2 - 1e-6)
}

/// Parts of a group that are no wider than [`WIDE`] and hold no seam of a source inside,
/// for a group that goes around or has lost a piece of such a seam.
fn parts(
    model: &Model,
    group: &[usize],
    round: &Round,
    kept: &BTreeSet<usize>,
    uses: &Uses,
) -> Result<Vec<Vec<usize>>> {
    let mut parts: Vec<(Vec<usize>, Reach)> = Vec::new();
    for &f in group {
        parts.push((vec![f], turn(model, f, round)?));
    }
    // Generators first: they make whole quarters, which the rings then join.
    let mut edges = Vec::new();
    for (e, two) in uses.iter().enumerate() {
        if two.len() == 2 && !kept.contains(&e) && owned(uses, e, group) {
            let at = places(&model.edges[e].curve)?;
            edges.push((round.generator(at, 0.1 * model.tolerance_mm).is_none(), e));
        }
    }
    edges.sort_unstable();
    for (_, e) in edges {
        let of = |f: usize| parts.iter().position(|(part, _)| part.contains(&f));
        let [Some(i), Some(j)] = [uses[e][0].0, uses[e][1].0].map(of) else {
            continue;
        };
        if i == j {
            continue;
        }
        let range = round.both(parts[i].1, parts[j].1);
        let faces = [&parts[i].0[..], &parts[j].0[..]].concat();
        if range[0][1] - range[0][0] > WIDE
            || round.long(range[1])
            || kept.iter().any(|&e| owned(uses, e, &faces))
        {
            continue;
        }
        parts[i] = (faces, range);
        parts.remove(j);
    }
    Ok((parts.into_iter().map(|(part, _)| part))
        .filter(|part| part.len() > 1)
        .collect())
}

/// One use of an edge on the rim with its track of angle and height.
struct Step {
    edge: usize,
    back: bool,
    /// The trim curve that the edge had, on the clock of the edge.
    old: Curve,
    track: Vec<[f64; 2]>,
}

/// Write the common face in the place of the first one; its seams.
fn join(
    model: &mut Model,
    group: &[usize],
    round: &Round,
    outward: bool,
    uses: &Uses,
) -> Result<Option<Vec<usize>>> {
    let inner = |e: usize| uses[e].iter().filter(|(f, _)| group.contains(f)).count() == 2;
    let mut from = BTreeMap::new();
    let mut seams = BTreeSet::new();
    for &f in group {
        let turned = face_reversed(model, f);
        for c in wires(&model.faces[f]).flat_map(|w| &model.loops[w].coedges) {
            if model.edges[c.edge].degenerate || c.trim().is_some() {
                return Ok(None);
            }
            if inner(c.edge) {
                seams.insert(c.edge);
                continue;
            }
            // One way to go on from every corner of the rim.
            let back = c.reversed ^ turned;
            let start = model.edges[c.edge].vertices[usize::from(back)];
            let old = if c.reversed {
                c.pcurve.reverse()?
            } else {
                c.pcurve.clone()
            };
            if from.insert(start, (c.edge, back, old)).is_some() {
                return Ok(None);
            }
        }
    }
    let mut loops = Vec::new();
    while let Some((start, mut at)) = from.pop_first() {
        let mut wire: Vec<Step> = Vec::new();
        loop {
            let (edge, back, old) = at;
            let last = wire.last().and_then(|s| s.track.last()).copied();
            let Some(track) = round.track(&model.edges[edge].curve, back, last)? else {
                return Ok(None);
            };
            wire.push(Step {
                edge,
                back,
                old,
                track,
            });
            let end = model.edges[edge].vertices[usize::from(!back)];
            if end == start {
                break;
            }
            let Some(following) = from.remove(&end) else {
                return Ok(None);
            };
            at = following;
        }
        // A rim around the whole carrier leaves no place for a seam. From a pole the first
        // edge goes on as if it came after the last one.
        let (first, last) = (wire[0].track[0], wire[wire.len() - 1].track.last().copied());
        let last = if round.pole(model.vertices[start].point) {
            let step = &wire[0];
            let again = round.track(&model.edges[step.edge].curve, step.back, last)?;
            again.map(|t| t[0])
        } else {
            last
        };
        if last.is_none_or(|l| (0..2).any(|k| (l[k] - first[k]).abs() > 1e-6)) {
            return Ok(None);
        }
        loops.push(wire);
    }
    let chart = match round.chart(outward, &loops, chart::CLOSE * model.tolerance_mm) {
        Some(None) => return Ok(None),
        Some(chart) => chart,
        None => None,
    };
    let sector = match chart {
        Some(_) => None,
        None => Sector::around(round, outward, &mut loops),
    };
    let surface = match (&chart, &sector) {
        (Some(chart), _) => chart.surface(),
        (None, Some(sector)) => sector.surface(),
        (None, None) => return Ok(None),
    };
    let mut outer = Vec::new();
    let mut holes = Vec::new();
    for wire in &loops {
        let mut coedges = Vec::new();
        let mut area = 0.;
        for step in wire {
            let curve = &model.edges[step.edge].curve;
            let trim = match (&chart, &sector) {
                (Some(chart), _) => chart.trim(curve, &surface, model.tolerance_mm)?,
                (None, Some(sector)) => {
                    let ends = [step.track[0], step.track[step.track.len() - 1]];
                    let ends = ends.map(|p| sector.uv(p));
                    let ends = if step.back { [ends[1], ends[0]] } else { ends };
                    match arcs::written(curve, &surface, ends, model.tolerance_mm)? {
                        None => arcs::moved(curve, &step.old, &surface, ends, model.tolerance_mm)?,
                        found => found,
                    }
                }
                (None, None) => None,
            };
            let Some(pcurve) = trim else {
                return Ok(None);
            };
            let pcurve = if step.back { pcurve.reverse()? } else { pcurve };
            area += swept(&pcurve)?;
            coedges.push(Coedge::new(step.edge, step.back, pcurve));
        }
        if area > 0. {
            outer.push(coedges);
        } else {
            holes.push(coedges);
        }
    }
    let Ok([outer]) = <[_; 1]>::try_from(outer) else {
        return Ok(None);
    };
    let first = model.loops.len();
    model.loops.push(Loop { coedges: outer });
    (model.loops).extend(holes.into_iter().map(|coedges| Loop { coedges }));
    model.faces[group[0]] = Face {
        surface,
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
