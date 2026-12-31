//! Take a strip of faces out of a body and close the gap: the faces along its
//! two sides are continued until they meet. Any surfaces will do; the new
//! edges are their sections. A strip is a fillet or a chamfer, open or closed
//! into a ring, of faces with four sides each. Balls in the corners where strips meet go
//! with them.
use super::reproject::{
    Places, certify, leading_away, reach, reaches, room_for, set_use, settle, stretch, wires,
};
use super::section::{Carrier, Section, domains};
use super::*;
use crate::boolean::trimmed_boolean::nearest;

const FIT_SHARE: f64 = 0.25;
/// Sine of an angle below which an edge only grazes a face.
const GRAZING: f64 = 0.05;

fn refused(message: impl Into<String>) -> Error {
    error(SUPPRESS_UNSUPPORTED, message)
}

pub(in super::super) struct Healed {
    pub(in super::super) model: Model,
    pub(in super::super) removed_edges: usize,
    pub(in super::super) new_edges: usize,
    /// Length of the new edges.
    pub(in super::super) length_mm: f64,
}

/// Face, loop and coedge.
type Use = [usize; 3];

/// One face of the strip. The first side goes from corner 0 to corner 1, the
/// second one lies across the strip from it.
struct Quad {
    /// Edges along the strip and their uses on the faces that stay.
    sides: [(usize, Use); 2],
    /// Flags of the same edges on the strip itself.
    reversed: [bool; 2],
    /// Edges across the strip at corners 0 and 1.
    ends: [usize; 2],
    /// Vertices at corners 0 and 1 of both sides.
    corners: [[usize; 2]; 2],
}

struct Strip<'a> {
    source: &'a Model,
    quads: Vec<Quad>,
    carriers: BTreeMap<usize, Carrier>,
    /// The vertex that stays for each vertex of the strip.
    merged: BTreeMap<usize, usize>,
    removed: BTreeSet<usize>,
    faces: &'a BTreeSet<usize>,
    /// What stays of the vertices of a ball between strips.
    hubs: BTreeSet<usize>,
}

/// The share of an edge, maybe past its end, at a known point.
fn along_to(
    curve: &Curve,
    end: usize,
    (point, far): ([f64; 3], f64),
    near: f64,
) -> Result<Option<f64>> {
    let [a, b] = curve.domain();
    for by in reaches(curve, far) {
        let Ok(long) = stretch(curve, if end == 0 { [-by, 1.] } else { [0., 1. + by] }) else {
            continue;
        };
        let (t, off) = nearest(&long, point)?;
        if off <= near {
            let share = (t - a) / (b - a);
            let own = (share - end as f64).abs() < 1e-12;
            return Ok(Some(if own { end as f64 } else { share }));
        }
    }
    Ok(None)
}

/// How many times a surface has to grow, so that a low wall reaches as far as a strip is wide.
fn widths(surface: &Surface, width: f64) -> Result<f64> {
    let [[a, b], [c, d]] = domains(surface);
    let (u, v) = (a.midpoint(b), c.midpoint(d));
    let at = |u: f64, v: f64| -> Result<[f64; 3]> {
        let p = surface.evaluate(u, v)?.point;
        Ok([p[0], p[1], p[2]])
    };
    let own = dist(at(a, v)?, at(b, v)?).min(dist(at(u, c)?, at(u, d)?));
    Ok((2. * width / own.max(width * 1e-3)).max(1.))
}

/// Which sides of a face with four sides lie along the strip, where both ways are possible.
#[derive(Clone, Copy)]
enum Along {
    Between([usize; 2]),
    Side(usize),
    /// Those where the neighbours go on smoothly.
    Smooth,
}

fn uses(model: &Model) -> BTreeMap<usize, Vec<Use>> {
    let mut all: BTreeMap<usize, Vec<Use>> = BTreeMap::new();
    for (f, record) in model.faces.iter().enumerate() {
        for wire in wires(record) {
            for (slot, coedge) in model.loops[wire].coedges.iter().enumerate() {
                all.entry(coedge.edge).or_default().push([f, wire, slot]);
            }
        }
    }
    all
}

/// Remove `faces`, a strip between two `supports`.
pub(in super::super) fn heal(
    source: &Model,
    faces: &BTreeSet<usize>,
    supports: [usize; 2],
    guard: &mut BudgetGuard,
) -> Result<Healed> {
    let along = Along::Between(supports);
    Strip::new(source, faces, along, &uses(source))?.close(guard)
}

/// Remove rounds that meet in balls.
pub(in super::super) fn heal_rounds(
    source: &Model,
    faces: &BTreeSet<usize>,
    guard: &mut BudgetGuard,
) -> Result<Healed> {
    Strip::new(source, faces, Along::Smooth, &uses(source))?.close(guard)
}

/// Remove one face together with the faces that continue it smoothly along the
/// strip, such as the other quarters of a chamfer around a cylinder. The strip
/// closes across its shorter direction first.
pub(in super::super) fn heal_face(
    source: &Model,
    face: usize,
    guard: &mut BudgetGuard,
) -> Result<(Healed, BTreeSet<usize>)> {
    let uses = uses(source);
    let wire = &source.loops[source.faces[face].outer].coedges;
    if !source.faces[face].holes.is_empty() || wire.len() != 4 {
        return Err(refused(format!(
            "Face {face} is not a patch with four sides"
        )));
    }
    let width = |k: usize| {
        let ends = |k: usize| {
            source.edges[wire[k].edge]
                .vertices
                .map(|v| source.vertices[v].point)
        };
        let [[a, b], [c, d]] = [ends(k + 1), ends((k + 3) % 4)];
        dist(a, b) + dist(c, d)
    };
    let first = usize::from(width(1) < width(0));
    let mut refusal = None;
    for along in [first, 1 - first] {
        let strip = grow(source, face, along, &uses, guard)?;
        match Strip::new(source, &strip, Along::Side(along), &uses).and_then(|s| s.close(guard)) {
            Ok(healed) => return Ok((healed, strip)),
            Err(e) if e.code == "BREP_RESOURCE_LIMIT" => return Err(e),
            Err(e) => refusal = refusal.or(Some(e)),
        }
    }
    Err(refusal.unwrap_or_else(|| refused(format!("Face {face} does not close"))))
}

/// The faces met smoothly when leaving `face` across its sides next to `along`.
fn grow(
    source: &Model,
    face: usize,
    along: usize,
    uses: &BTreeMap<usize, Vec<Use>>,
    guard: &mut BudgetGuard,
) -> Result<BTreeSet<usize>> {
    let mut strip = BTreeSet::from([face]);
    for side in [along + 1, (along + 3) % 4] {
        let mut leaving = [face, source.faces[face].outer, side];
        loop {
            guard.tick()?;
            let edge = source.loops[leaving[1]].coedges[leaving[2]].edge;
            let Some(&next) = uses[&edge].iter().find(|u| u[0] != leaving[0]) else {
                break;
            };
            let record = &source.faces[next[0]];
            let quad = record.holes.is_empty() && source.loops[next[1]].coedges.len() == 4;
            if strip.contains(&next[0]) || !quad || !smooth(source, [leaving, next])? {
                break;
            }
            strip.insert(next[0]);
            leaving = [next[0], next[1], (next[2] + 2) % 4];
        }
    }
    Ok(strip)
}

/// Whether two faces have the same tangent planes along their common edge.
pub(in super::super) fn smooth(source: &Model, sides: [Use; 2]) -> Result<bool> {
    for share in [0.1, 0.5, 0.9] {
        let mut normals = [[0.; 3]; 2];
        for (normal, [f, wire, slot]) in normals.iter_mut().zip(sides) {
            let coedge = &source.loops[wire].coedges[slot];
            let along = if coedge.reversed { 1. - share } else { share };
            let [u, v] = source.coedge_uv_sampler(coedge)?(along)?;
            let Some(n) = source.faces[f].surface.evaluate(u, v)?.unit_normal() else {
                return Ok(false);
            };
            *normal = n;
        }
        if dot(normals[0], normals[1]).abs() < 1. - 1e-8 {
            return Ok(false);
        }
    }
    Ok(true)
}

impl<'a> Strip<'a> {
    fn new(
        source: &'a Model,
        faces: &'a BTreeSet<usize>,
        way: Along,
        uses: &BTreeMap<usize, Vec<Use>>,
    ) -> Result<Self> {
        let mut quads = Vec::new();
        let mut balls = Vec::new();
        for &f in faces {
            let record = &source.faces[f];
            let wire = &source.loops[record.outer].coedges;
            let stays = |edge: usize| uses[&edge].iter().any(|u| !faces.contains(&u[0]));
            if record.holes.is_empty() && !wire.iter().any(|c| stays(c.edge)) {
                balls.push(f);
                continue;
            }
            if !record.holes.is_empty() || wire.len() != 4 {
                return Err(refused(format!(
                    "Face {f} of the strip is not a patch with four sides"
                )));
            }
            if let Some(c) = wire.iter().find(|c| source.edges[c.edge].degenerate) {
                return Err(refused(format!("Edge {} of face {f} is a pole", c.edge)));
            }
            let outside = |k: usize| {
                uses[&wire[k].edge]
                    .iter()
                    .find(|u| !faces.contains(&u[0]))
                    .copied()
            };
            let along = |k: usize| {
                let [Some(p), Some(q)] = [outside(k), outside(k + 2)] else {
                    return None;
                };
                Some([p, q])
            };
            let named = |k: usize| -> Result<bool> {
                let Some(sides) = along(k) else {
                    return Ok(false);
                };
                Ok(match way {
                    Along::Between(s) => {
                        let both = sides.map(|u| u[0]);
                        s == both || s == [both[1], both[0]]
                    }
                    Along::Side(_) => true,
                    Along::Smooth => {
                        smooth(source, [[f, record.outer, k], sides[0]])?
                            && smooth(source, [[f, record.outer, k + 2], sides[1]])?
                    }
                })
            };
            let k = match [named(0)?, named(1)?] {
                [true, true] => match way {
                    Along::Side(k) => k,
                    _ => 0,
                },
                [true, false] => 0,
                [false, true] => 1,
                // A strip may pass from one support to the next.
                _ if along(0).is_some() && along(1).is_none() => 0,
                _ if along(1).is_some() && along(0).is_none() => 1,
                _ => {
                    return Err(refused(format!(
                        "Face {f} does not lie between two faces that stay"
                    )));
                }
            };
            let Some([p, q]) = along(k) else {
                return Err(refused(format!(
                    "Face {f} does not lie between two faces that stay"
                )));
            };
            let start = |k: usize| {
                let c = &wire[k % 4];
                source.edges[c.edge].vertices[usize::from(c.reversed)]
            };
            quads.push(Quad {
                sides: [(wire[k].edge, p), (wire[k + 2].edge, q)],
                reversed: [wire[k].reversed, wire[k + 2].reversed],
                ends: [wire[(k + 3) % 4].edge, wire[k + 1].edge],
                corners: [[start(k), start(k + 1)], [start(k + 3), start(k + 2)]],
            });
        }
        let mut merged = BTreeMap::new();
        let around = |f: usize| &source.loops[source.faces[f].outer].coedges;
        let ends = (quads.iter())
            .flat_map(|q| [0, 1].map(|end| [q.corners[0][end], q.corners[1][end]]))
            .chain(
                (balls.iter())
                    .flat_map(|&f| around(f).iter().map(|c| source.edges[c.edge].vertices)),
            );
        for pair in ends {
            let root = |mut v: usize| {
                while let Some(&next) = merged.get(&v).filter(|&&n| n != v) {
                    v = next;
                }
                v
            };
            let [p, q] = pair.map(root);
            merged.insert(p.max(q), p.min(q));
            merged.insert(p.min(q), p.min(q));
        }
        let flat: BTreeMap<usize, usize> = merged
            .keys()
            .map(|&v| {
                let mut root = v;
                while merged[&root] != root {
                    root = merged[&root];
                }
                (v, root)
            })
            .collect();
        let removed = quads
            .iter()
            .flat_map(|q| q.ends.into_iter().chain([q.sides[1].0]))
            .chain(balls.iter().flat_map(|&f| around(f).iter().map(|c| c.edge)))
            .collect();
        let hubs = (balls.iter())
            .flat_map(|&f| around(f))
            .map(|c| flat[&source.edges[c.edge].vertices[0]])
            .collect();
        let mut carriers = BTreeMap::new();
        for quad in &quads {
            let sides = quad.sides.map(|(_, u)| u[0]);
            if sides[0] == sides[1] {
                return Err(refused(format!(
                    "Both sides of the strip lie on face {}",
                    sides[0]
                )));
            }
            for f in sides {
                if let std::collections::btree_map::Entry::Vacant(free) = carriers.entry(f) {
                    let width = (0..2)
                        .map(|end| {
                            let [p, q] =
                                [0, 1].map(|s| source.vertices[quad.corners[s][end]].point);
                            dist(p, q)
                        })
                        .fold(0., f64::max);
                    let surface = &source.faces[f].surface;
                    free.insert(Carrier::reaching(surface, widths(surface, width)?)?);
                }
            }
        }
        Ok(Self {
            source,
            quads,
            carriers,
            merged: flat,
            removed,
            faces,
            hubs,
        })
    }

    /// Follow the edges that led to the strip to the surface on its other side.
    fn corners(&self, guard: &mut BudgetGuard) -> Result<(Places, BTreeMap<usize, [f64; 2]>)> {
        let tolerance = self.source.tolerance_mm * 8.;
        let own: BTreeSet<usize> = self
            .quads
            .iter()
            .map(|q| q.sides[0].0)
            .chain(self.removed.iter().copied())
            .collect();
        // Edges that cross the other side steeply tell the place best.
        let mut met: Vec<(f64, usize, [usize; 2], usize, f64)> = Vec::new();
        let mut found = Vec::new();
        for (e, edge) in self.source.edges.iter().enumerate() {
            if own.contains(&e) || edge.degenerate {
                continue;
            }
            for end in 0..2 {
                let v = edge.vertices[end];
                let Some((across, width)) = self.quads.iter().find_map(|q| {
                    let side = (0..2).find(|&s| q.corners[s].contains(&v))?;
                    let slot = usize::from(q.corners[side][1] == v);
                    let other = self.source.vertices[q.corners[1 - side][slot]].point;
                    let width = dist(self.source.vertices[v].point, other);
                    Some((q.sides[1 - side].1[0], width))
                }) else {
                    continue;
                };
                guard.tick()?;
                let target = &self.carriers[&across];
                // A short straight edge may have to grow much.
                let [p, q] = edge.vertices.map(|v| self.source.vertices[v].point);
                let far = (width / dist(p, q).max(self.source.tolerance_mm)).max(1.);
                let hit = reach(&edge.curve, end, target, far)?;
                let steep = match hit {
                    Some((share, uv)) => {
                        let curve = stretch(&edge.curve, [share.min(0.), share.max(1.)])?;
                        let [a, b] = edge.curve.domain();
                        let [from, to] = curve.domain();
                        let along = curve.evaluate((a + (b - a) * share).clamp(from, to))?.d1;
                        let [_, du, dv] = target.jet(uv)?;
                        let n = cross(du, dv);
                        let along = along.map_or([0.; 3], |d| [d[0], d[1], d[2]]);
                        dot(n, along).abs() / (norm(n) * norm(along)).max(f64::MIN_POSITIVE)
                    }
                    None => 0.,
                };
                met.push((steep, e, [end, v], across, far));
                found.push(hit);
            }
        }
        let mut order: Vec<usize> = (0..met.len()).collect();
        order.sort_by(|&a, &b| met[b].0.total_cmp(&met[a].0));
        let mut places = Places::new();
        let mut shares: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
        for i in order {
            let (steep, e, [end, v], across, far) = met[i];
            let root = self.merged[&v];
            let known = places.get(&root).map(|p| p.0);
            let share = match (found[i], known) {
                (Some((share, uv)), None) => {
                    let point = self.carriers[&across].jet(uv)?[0];
                    places.insert(root, (point, uv));
                    share
                }
                // An edge that runs out along the other side ends at the known place.
                (_, Some(known)) if steep < GRAZING => {
                    along_to(&self.source.edges[e].curve, end, (known, far), tolerance)?
                        .ok_or_else(|| {
                            refused(format!(
                                "Edge {e} does not lead to the common point of face {across}"
                            ))
                        })?
                }
                (Some((share, uv)), Some(known)) => {
                    let gap = dist(known, self.carriers[&across].jet(uv)?[0]);
                    if gap > tolerance {
                        return Err(refused(format!(
                            "The faces around vertex {v} do not meet in one point ({gap} mm)"
                        )));
                    }
                    share
                }
                (None, _) => {
                    return Err(refused(format!(
                        "Edge {e} does not reach face {across} on the other side of the strip"
                    )));
                }
            };
            shares.entry(e).or_insert([0., 1.])[end] = share;
        }
        for &hub in &self.hubs {
            if let std::collections::btree_map::Entry::Vacant(place) = places.entry(hub) {
                place.insert(self.hub(hub, guard)?);
            }
        }
        for (q, end) in self.quads.iter().flat_map(|q| [(q, 0), (q, 1)]) {
            let root = self.merged[&q.corners[0][end]];
            if places.contains_key(&root) {
                continue;
            }
            // No edge leads here: the corner stays across the side.
            let end = if q.reversed[0] { 1 - end } else { end };
            let mut section = self.between(q, [[0.; 3]; 2]);
            let start = self.starts(q, end)?;
            let (point, _) = section.station(section.old.domain()[end], Some(start))?;
            places.insert(root, (point, section.stations[0].uv[0]));
        }
        for (e, [low, high]) in &shares {
            if low >= high {
                return Err(refused(format!("Edge {e} would disappear")));
            }
        }
        Ok((places, shares))
    }

    /// Where the faces around a ball meet once it is gone.
    fn hub(&self, root: usize, guard: &mut BudgetGuard) -> Result<([f64; 3], [f64; 2])> {
        let mut around: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
        for (q, end) in self.quads.iter().flat_map(|q| [(q, 0), (q, 1)]) {
            if self.merged[&q.corners[0][end]] != root {
                continue;
            }
            let end = if q.reversed[0] { 1 - end } else { end };
            let [far, near] = self.starts(q, end)?;
            around.insert(q.sides[1].1[0], far);
            around.insert(q.sides[0].1[0], near);
        }
        let apart = || {
            refused(format!(
                "The faces around vertex {root} do not meet in one point"
            ))
        };
        if around.len() < 3 {
            return Err(apart());
        }
        let mut at = self.source.vertices[root].point;
        for _ in 0..64 {
            guard.tick()?;
            // The point next to all tangent planes.
            let (mut square, mut side, mut off) = ([[0.; 3]; 3], [0.; 3], 0f64);
            for (face, uv) in &mut around {
                let carrier = &self.carriers[face];
                *uv = carrier.foot(at, [0.; 3], *uv)?[0];
                let [p, du, dv] = carrier.jet(*uv)?;
                let n = cross(du, dv);
                let n = mul(n, 1. / norm(n));
                let height = dot(n, sub(p, at));
                off = off.max(dist(p, at));
                for i in 0..3 {
                    side[i] += height * n[i];
                    (0..3).for_each(|k| square[i][k] += n[i] * n[k]);
                }
            }
            if off <= self.source.tolerance_mm * 0.01 {
                break;
            }
            let [a, b, c] = square;
            let volume = dot(a, cross(b, c));
            if volume.abs() < 1e-9 {
                return Err(apart());
            }
            let step = add(
                mul(cross(b, c), side[0]),
                add(mul(cross(c, a), side[1]), mul(cross(a, b), side[2])),
            );
            at = add(at, mul(step, 1. / volume));
        }
        for (face, uv) in &around {
            if dist(self.carriers[face].jet(*uv)?[0], at) > self.source.tolerance_mm * 8. {
                return Err(apart());
            }
        }
        let uv = around.values().next().copied().ok_or_else(apart)?;
        Ok((at, uv))
    }

    /// The new edge follows the first side, which lies on the second carrier.
    fn between(&self, quad: &Quad, shift: [[f64; 3]; 2]) -> Section<'_> {
        let [near, far] = quad.sides.map(|(_, u)| &self.carriers[&u[0]]);
        let old = &self.source.edges[quad.sides[0].0].curve;
        Section {
            carriers: [far, near],
            old,
            shift,
            common: [0.; 3],
            stations: Vec::new(),
            touches: Vec::new(),
        }
    }

    /// Parameters on both carriers at an end of the first edge.
    fn starts(&self, quad: &Quad, end: usize) -> Result<[[f64; 2]; 2]> {
        let at = |side: usize, end: usize| {
            let (_, [_, wire, slot]) = quad.sides[side];
            let coedge = &self.source.loops[wire].coedges[slot];
            let point = self.source.coedge_uv_sampler(coedge)?;
            point(if coedge.reversed {
                1. - end as f64
            } else {
                end as f64
            })
        };
        // Along the strip the second side runs the other way.
        let other = if quad.reversed[0] == quad.reversed[1] {
            1 - end
        } else {
            end
        };
        Ok([at(1, other)?, at(0, end)?])
    }

    fn close(&self, guard: &mut BudgetGuard) -> Result<Healed> {
        let source = self.source;
        let (places, shares) = self.corners(guard)?;
        let mut staged = source.clone();
        let everywhere: Places = self
            .merged
            .iter()
            .map(|(&v, root)| (v, places[root]))
            .collect();
        let mut touched = leading_away(source, &mut staged, &shares, &everywhere, guard)?;
        let fine = source.tolerance_mm * FIT_SHARE;
        let mut length_mm = 0.;
        let mut changed: BTreeSet<usize> = shares.keys().copied().collect();
        for quad in &self.quads {
            let (edge, near) = quad.sides[0];
            let named = |e: Error| error(e.code, format!("Edge {edge}: {}", e.message));
            let vertices = source.edges[edge].vertices;
            let ends = vertices.map(|v| everywhere[&v].0);
            let shift = [0, 1].map(|i| sub(ends[i], source.vertices[vertices[i]].point));
            let mut section = self.between(quad, shift);
            section.walk(self.starts(quad, 0)?, guard).map_err(named)?;
            for (station, end) in [(0, ends[0]), (section.stations.len() - 1, ends[1])] {
                let uv = section.stations[station].uv[0];
                if dist(section.carriers[0].jet(uv)?[0], end) > source.tolerance_mm * 8. {
                    return Err(refused(format!(
                        "Edge {edge} does not lead from corner to corner"
                    )));
                }
            }
            let curve = section.curve(ends, fine, guard).map_err(named)?;
            let sampler = CurveSampler::new(&curve)?;
            let mut last = ends[0];
            for i in 1..=32 {
                let p = sampler.point_at_fraction3(f64::from(i) / 32.)?;
                length_mm += dist(last, p);
                last = p;
            }
            let pcurves =
                [0, 1].map(|side| section.pcurve(&curve, side, fine, guard).map_err(named));
            let [on_far, on_near] = pcurves;
            staged.edges[edge].curve = curve;
            changed.insert(edge);
            set_use(&mut staged, near[1], near[2], on_near?)?;
            // The far face now uses the same edge.
            let (_, far) = quad.sides[1];
            let coedge = &mut staged.loops[far[1]].coedges[far[2]];
            let with_strip = coedge.reversed == quad.reversed[1];
            coedge.edge = edge;
            coedge.reversed = quad.reversed[0] ^ with_strip;
            set_use(&mut staged, far[1], far[2], on_far?)?;
            touched.extend([near[0], far[0]]);
        }
        for (&v, &(point, _)) in &everywhere {
            staged.vertices[v].point = point;
        }
        for edge in &mut staged.edges {
            for v in &mut edge.vertices {
                *v = self.merged.get(v).copied().unwrap_or(*v);
            }
        }
        for &f in self.faces {
            staged.loops[source.faces[f].outer].coedges.clear();
        }
        for wire in &mut staged.loops {
            wire.coedges.retain(|c| !self.removed.contains(&c.edge));
        }
        for f in touched {
            staged.faces[f].surface = room_for(&staged, f, None, f)?;
            settle(&mut staged, f, &changed);
        }
        certify(&staged, &changed, None, source.tolerance_mm * 8., guard)?;
        let rings = self.faces.iter().map(|&f| source.faces[f].outer).collect();
        let vertices = self
            .merged
            .iter()
            .filter(|(v, root)| v != root)
            .map(|(&v, _)| v)
            .collect();
        let model = super::super::suppression::compact(
            &staged,
            self.faces,
            &rings,
            &self.removed,
            &vertices,
        )?;
        Ok(Healed {
            model,
            removed_edges: self.removed.len(),
            new_edges: self.quads.len(),
            length_mm,
        })
    }
}
