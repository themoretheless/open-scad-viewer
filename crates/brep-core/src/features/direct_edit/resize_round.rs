//! Give the rounds of a body another radius, or take them away: the round is taken out,
//! its walls go on to their common edge, and the edge is rounded anew.
//!
//! Balls in corners go with the edges that meet there. A round that rolls around the end
//! of the chosen one is taken out before it and put back after it.
use super::replace::heal::{heal_rounds, smooth};
use super::*;
use crate::boolean::trimmed_boolean::edge_finish::{Finish, finish_edges, lying_on};
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, recognize_analytic_surface, seen_spindle_torus,
};

mod whole;
use whole::whole_rounds;

pub const ROUND_REFUSED: &str = "BREP_ROUND_REFUSED";

fn refused(message: impl Into<String>) -> Error {
    error(ROUND_REFUSED, message)
}

#[derive(Clone, Debug)]
pub struct ResizedRounds {
    pub model: Model,
    /// Edges that have the new radius, or none.
    pub edges: usize,
    /// Edges that were rounded anew as they were.
    pub kept_edges: usize,
    /// Smallest and largest radius before.
    pub radius_mm: [f64; 2],
}

/// A face of a body as a part of its rounds.
enum Part {
    /// A strip along an edge: the slots of its two sides along the strip, each of
    /// one or more edges.
    Strip {
        radius: f64,
        sides: [Vec<usize>; 2],
    },
    Ball,
    Other,
}

/// The carrier of a round that is possible for a face.
fn round_carrier(model: &Model, face: usize) -> Option<AnalyticPrimitive> {
    let near = 4. * model.tolerance_mm;
    let surface = &model.faces[face].surface;
    match recognize_analytic_surface(surface, near) {
        Ok(Some(found)) => Some(found.primitive),
        _ if surface.degree_u == 2 && surface.degree_v == 2 => {
            seen_spindle_torus(surface, near).ok().flatten()
        }
        _ => None,
    }
}

/// The place of a point in the section of a strip.
type Placed = Box<dyn Fn([f64; 3]) -> [f64; 3]>;

fn part(model: &Model, face: usize) -> Result<Part> {
    let record = &model.faces[face];
    if !record.holes.is_empty() {
        return Ok(Part::Other);
    }
    let near = 4. * model.tolerance_mm;
    let Some(primitive) = round_carrier(model, face) else {
        return Ok(Part::Other);
    };
    let wire = &model.loops[record.outer].coedges;
    let points = |slot: usize| -> Result<Vec<[f64; 3]>> {
        let curve = &model.edges[wire[slot].edge].curve;
        let [a, b] = curve.domain();
        (0..=4)
            .map(|i| {
                let p = curve
                    .evaluate((a + (b - a) * f64::from(i) / 4.).min(b))?
                    .point;
                Ok([p[0], p[1], p[2]])
            })
            .collect()
    };
    // Whether all points of an edge have the same place in the section of the strip.
    let (radius, place): (f64, Placed) = match primitive {
        AnalyticPrimitive::Sphere { .. } => return Ok(Part::Ball),
        AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius,
        } => (
            radius,
            Box::new(move |p| {
                let v = sub(p, point);
                sub(v, mul(axis, dot(v, axis)))
            }),
        ),
        AnalyticPrimitive::Torus {
            center,
            axis,
            minor_radius,
            ..
        } => (
            minor_radius,
            Box::new(move |p| {
                let v = sub(p, center);
                let z = dot(v, axis);
                [norm(sub(v, mul(axis, z))), z, 0.]
            }),
        ),
        _ => return Ok(Part::Other),
    };
    let mut along = Vec::new();
    for slot in 0..wire.len() {
        let places: Vec<_> = points(slot)?.into_iter().map(&place).collect();
        if places.iter().all(|p| dist(*p, places[0]) <= near) {
            along.push(slot);
        }
    }
    // Two sides, each of edges that follow each other, with one edge between them at either end.
    let starts: Vec<usize> = (along.iter().copied())
        .filter(|slot| !along.contains(&((slot + wire.len() - 1) % wire.len())))
        .collect();
    let [a, b] = starts[..] else {
        return Ok(Part::Other);
    };
    if along.len() + 2 != wire.len() {
        return Ok(Part::Other);
    }
    let run = |from: usize| -> Vec<usize> {
        (0..wire.len())
            .map(|k| (from + k) % wire.len())
            .take_while(|slot| along.contains(slot))
            .collect()
    };
    Ok(Part::Strip {
        radius,
        sides: [run(a), run(b)],
    })
}

struct Strip {
    radius: f64,
    /// The edge that stays when the strip is taken out.
    edge: usize,
    /// Strips of one number follow each other along smooth edges.
    chain: usize,
    /// Corners within a side, where another wall begins, with the edges of the other side.
    corners: Vec<(usize, Vec<usize>)>,
}

#[derive(Default)]
struct Group {
    strips: BTreeMap<usize, Strip>,
    balls: BTreeSet<usize>,
    /// Rounds that roll around an end of a strip.
    over: BTreeSet<usize>,
}

/// The strips and balls that hang together with some faces.
fn group(model: &Model, seeds: &[usize]) -> Result<Group> {
    let mut uses: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
    for (f, record) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&record.outer).chain(&record.holes) {
            for (slot, c) in model.loops[wire].coedges.iter().enumerate() {
                uses.entry(c.edge).or_default().push([f, wire, slot]);
            }
        }
    }
    let mut out = Group::default();
    // Faces with the chain that leads to them; a ball ends all chains.
    let mut open: Vec<(usize, Option<usize>)> = seeds.iter().map(|&f| (f, None)).collect();
    let mut chains = 0;
    while let Some((f, chain)) = open.pop() {
        if out.strips.contains_key(&f) || out.balls.contains(&f) {
            continue;
        }
        let own = &model.faces[f];
        let wire = &model.loops[own.outer].coedges;
        let across = |slot: usize| {
            let from = [f, own.outer, slot];
            let all = &uses[&wire[slot].edge];
            (all.len() == 2).then(|| [from, *all.iter().find(|u| **u != from).unwrap_or(&from)])
        };
        let ends: Vec<usize> = match part(model, f)? {
            Part::Strip { radius, sides } => {
                let mut walls = [BTreeSet::new(), BTreeSet::new()];
                let mut even = true;
                for (side, walls) in sides.iter().zip(&mut walls) {
                    for &slot in side {
                        let Some(both) = across(slot).filter(|b| b[0][0] != b[1][0]) else {
                            return Err(refused(format!("Face {f} is no round between two walls")));
                        };
                        even &= smooth(model, both)?;
                        walls.insert(both[1][0]);
                    }
                }
                if !even || !walls[0].is_disjoint(&walls[1]) {
                    return Err(refused(format!(
                        "Face {f} is no round: it does not leave two walls smoothly"
                    )));
                }
                let chain = chain.unwrap_or_else(|| {
                    chains += 1;
                    chains
                });
                let edge = wire[sides[0][0]].edge;
                let mut corners = Vec::new();
                for (k, side) in sides.iter().enumerate() {
                    let start = |slot: usize| {
                        let c = &wire[slot];
                        model.edges[c.edge].vertices[usize::from(c.reversed)]
                    };
                    let other = sides[1 - k].iter().map(|&slot| wire[slot].edge);
                    let other: Vec<usize> = other.collect();
                    corners.extend(side[1..].iter().map(|&slot| (start(slot), other.clone())));
                }
                out.strips.insert(
                    f,
                    Strip {
                        radius,
                        edge,
                        chain,
                        corners,
                    },
                );
                (0..wire.len())
                    .filter(|s| !sides.iter().any(|side| side.contains(s)))
                    .collect()
            }
            Part::Ball if chain.is_some() => {
                out.balls.insert(f);
                (0..wire.len())
                    .filter(|s| !model.edges[wire[*s].edge].degenerate)
                    .collect()
            }
            _ if chain.is_none() => {
                return Err(refused(format!(
                    "Face {f} is no round of one radius along an edge"
                )));
            }
            _ => return Err(refused("The round fades out into another face")),
        };
        let ball = out.balls.contains(&f);
        for slot in ends {
            let Some(both) = across(slot) else {
                return Err(refused("A round ends at an open edge"));
            };
            let [next, _, at] = both[1];
            let strip = match part(model, next)? {
                Part::Strip { sides, .. } => Some(sides.iter().any(|side| side.contains(&at))),
                _ => None,
            };
            let level = smooth(model, both)?;
            if !level && ball {
                return Err(refused("A ball does not leave all its neighbours smoothly"));
            }
            if !level && strip != Some(false) {
                continue;
            }
            if strip == Some(true) {
                if ball {
                    return Err(refused("Another round rolls around a ball"));
                }
                out.over.insert(next);
                continue;
            }
            let own = out.strips.get(&f).map(|s| s.chain).filter(|_| level);
            // Two ways around a ring may meet in one chain.
            if let (Some(own), Some(met)) = (own, out.strips.get(&next).map(|s| s.chain)) {
                for strip in out.strips.values_mut().filter(|s| s.chain == met) {
                    strip.chain = own;
                }
                for (_, chain) in open.iter_mut().filter(|(_, c)| *c == Some(met)) {
                    *chain = Some(own);
                }
            }
            // Behind a ball or a sharp corner of two rounds another chain starts.
            let chain = own.unwrap_or_else(|| {
                chains += 1;
                chains
            });
            open.push((next, Some(chain)));
        }
    }
    Ok(out)
}

/// An edge that a round left behind.
struct Bare {
    edge: usize,
    radius: f64,
    chain: usize,
    /// Belongs to the chosen faces themselves, not only to rounds that meet them.
    chosen: bool,
}

/// The body without the rounds that were taken out together.
struct Layer {
    model: Model,
    edges: Vec<Bare>,
    /// What is wrong with the sharp body. The walls of a thin bend cross before the new
    /// round is put in, so this counts only if the finished body is wrong as well.
    trouble: Option<Error>,
}

/// Take out the rounds of some faces, and before them those that roll around their ends.
/// The last layer is that of the faces themselves.
fn take_out(
    model: &Model,
    seeds: &[usize],
    depth: usize,
    guard: &mut BudgetGuard,
) -> Result<Vec<Layer>> {
    if depth > 8 {
        return Err(refused("Too many rounds roll around each other"));
    }
    let (mut now, mut seeds) = match whole_rounds(model, seeds)? {
        Some(joined) => joined,
        None => (model.clone(), seeds.to_vec()),
    };
    seeds = whole::strips_at_balls(&now, &seeds)?;
    let mut found = group(&now, &seeds)?;
    if found.strips.values().any(|s| !s.corners.is_empty()) {
        now = whole::cut_across(&now, &found)?;
        found = group(&now, &seeds)?;
    }
    let mut layers: Vec<Layer> = Vec::new();
    while !found.over.is_empty() {
        let over: Vec<usize> = found.over.iter().copied().collect();
        let before = take_out(&now, &over, depth + 1, guard)?;
        let next = (before.last())
            .map(|l| l.model.clone())
            .ok_or_else(|| refused("A round could not be taken out"))?;
        for seed in &mut seeds {
            let id = &now.1.faces[*seed];
            *seed = (next.1.faces.iter())
                .position(|x| x == id)
                .ok_or_else(|| refused("The chosen round went with another one"))?;
        }
        layers.extend(before);
        now = next;
        found = group(&now, &seeds)?;
    }
    let faces: BTreeSet<usize> = (found.strips.keys()).chain(&found.balls).copied().collect();
    let healed = heal_rounds(&now, &faces, guard).map_err(|e| {
        if e.code == "BREP_RESOURCE_LIMIT" {
            return e;
        }
        refused(format!(
            "The walls beside the round do not go on to a common edge ({})",
            e.message
        ))
    })?;
    let healed = healed.model;
    let trouble = (super::order::in_order(&now, &healed, None).err()).map(|e| {
        refused(format!(
            "Another part of the body stands where the walls beside the round would meet ({})",
            e.message
        ))
    });
    let chains: BTreeSet<usize> = (seeds.iter())
        .filter_map(|f| found.strips.get(f).map(|s| s.chain))
        .collect();
    let mut edges = Vec::new();
    for strip in found.strips.values() {
        let id = &now.1.edges[strip.edge];
        let edge = (healed.1.edges.iter())
            .position(|x| x == id)
            .ok_or_else(|| refused("The edge under a round is lost"))?;
        edges.push(Bare {
            edge,
            radius: strip.radius,
            chain: strip.chain,
            chosen: chains.contains(&strip.chain),
        });
    }
    layers.push(Layer {
        model: healed,
        edges,
        trouble,
    });
    Ok(layers)
}

/// Give the rounds of some faces another radius; without one they go away. With
/// `connected` the rounds that meet them in a ball change too, else they stay as they are.
pub fn resize_rounds(
    source: &Model,
    faces: &[usize],
    radius_mm: Option<f64>,
    connected: bool,
    budget: &Budget,
) -> Result<ResizedRounds> {
    source.validate()?;
    if faces.is_empty() || faces.iter().any(|f| *f >= source.faces.len()) {
        return Err(refused("Choose the face of a round"));
    }
    let owned: usize = (source.bodies.iter())
        .map(|b| 1 + b.inner_shells.len())
        .sum();
    if owned != source.shells.len() || source.shells.iter().any(|s| !s.closed) {
        return Err(refused(
            "The body is not closed; close its gaps before changing a round",
        ));
    }
    let mut guard = budget.guard("resize-round");
    let layers = take_out(source, faces, 0, &mut guard)?;
    let trouble = layers.iter().find_map(|l| l.trouble.clone());
    let near = 10. * source.tolerance_mm;
    let mut out = None;
    let (mut edges, mut kept_edges) = (0, 0);
    let mut radii = [f64::INFINITY, 0f64];
    for (i, layer) in layers.iter().rev().enumerate() {
        let mut now = out.take().unwrap_or_else(|| layer.model.clone());
        // Edges with the radius that they get.
        let mut wanted: Vec<(&Bare, f64)> = Vec::new();
        for bare in &layer.edges {
            if i == 0 && (connected || bare.chosen) {
                edges += 1;
                radii = [radii[0].min(bare.radius), radii[1].max(bare.radius)];
                wanted.extend(radius_mm.map(|r| (bare, r)));
            } else {
                kept_edges += 1;
                wanted.push((bare, bare.radius));
            }
        }
        // Where different radii meet in a corner the largest one leads.
        wanted.sort_by(|a, b| b.1.total_cmp(&a.1));
        for same in wanted.chunk_by(|a, b| (a.1 - b.1).abs() <= near) {
            let mut left = BTreeSet::new();
            // An arc may have another place now: the new round finds it from its neighbours.
            let mut lost: BTreeSet<usize> = same.iter().map(|(bare, _)| bare.chain).collect();
            for (bare, _) in same {
                let on = lying_on(&layer.model, &now, bare.edge, near)?;
                if !on.is_empty() {
                    lost.remove(&bare.chain);
                }
                left.extend(on);
            }
            if !lost.is_empty() {
                return Err(refused(
                    "An edge of another round disappears; change that round first",
                ));
            }
            let left: Vec<usize> = left.into_iter().collect();
            let finish = Finish::Round {
                radius_mm: same[0].1,
            };
            let done = finish_edges(&now, &left, finish).map_err(|e| {
                // Its edges are none of the given body.
                let _ = crate::refusal::take_edges(&e);
                if nurbs_core::numerics::progress::is_cancelled(&e) {
                    return e;
                }
                if let Some(trouble) = &trouble {
                    return trouble.clone();
                }
                refused(format!("The radius does not fit: {}", e.message))
            })?;
            // The new round goes on along smooth edges, where there was none before.
            let bare: BTreeSet<usize> = layer.edges.iter().map(|b| b.edge).collect();
            for e in done.runs.iter().flat_map(|r| &r.edges) {
                if left.contains(e) {
                    continue;
                }
                for sharp in lying_on(&now, &layer.model, *e, near)? {
                    if !bare.contains(&sharp) {
                        return Err(refused(
                            "The new round would go on along an edge that is sharp now",
                        ));
                    }
                }
            }
            now = done.model;
        }
        out = Some(now);
    }
    let mut model = out.ok_or_else(|| refused("A round could not be taken out"))?;
    if let Some(trouble) = trouble {
        super::order::in_order(source, &model, None).map_err(|_| trouble)?;
    }
    model.inherit_topology_ids(&[source]);
    model.refresh_change_set(&[source]);
    model.validate()?;
    Ok(ResizedRounds {
        model,
        edges,
        kept_edges,
        radius_mm: radii,
    })
}
