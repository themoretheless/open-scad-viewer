//! The faces of both solids in parts: which boundaries divide them, on which
//! side of the other solid each part lies, and which parts the result keeps.
use super::contacts::{heading, nearest};
use super::nodes::{Contacts, boundary};
use super::sections::Found;
use super::shells::{Probe, group};
use super::twofold::{self, Seam, find};
use super::*;
use crate::FaceUse;
use std::ops::Range;

/// Place of a part of a face against the other solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Inside,
    Outside,
    /// On a face of the other solid that looks the same way.
    Same,
    Opposite,
}

impl Place {
    /// Faces that both solids share are taken from the first one.
    fn kept(self, side: usize, operation: &str) -> bool {
        match (operation, side) {
            ("difference", 0) => matches!(self, Self::Outside | Self::Opposite),
            ("difference", _) => self == Self::Inside,
            ("union", 0) => matches!(self, Self::Outside | Self::Same),
            ("union", _) => self == Self::Outside,
            (_, 0) => matches!(self, Self::Inside | Self::Same),
            _ => self == Self::Inside,
        }
    }
}

/// A part of a face with its place, once known.
struct Part {
    side: usize,
    face: usize,
    region: Region,
    place: Option<Place>,
}

/// A stretch of an edge between two nodes that touches the other solid.
#[derive(Default)]
pub(super) struct Stretches {
    /// The same stretch on the first solid, and whether it runs backwards.
    twin: BTreeMap<EKey, (EKey, bool)>,
    /// Stretches with a face of the other solid around them.
    touching: BTreeSet<EKey>,
    /// Stretches inside a face.
    inside: BTreeMap<(usize, usize), Vec<Laid>>,
}

/// A stretch on a face: ends, key, and pcurve with its ends.
type Laid = ([VKey; 2], EKey, Curve, [Uv; 2]);

fn key_of(asm: &Assembler<'_>, side: usize, edge: usize, t: f64) -> (EKey, Uv) {
    let [a, b] = asm.src[side].edges[edge].curve.domain();
    let Some(table) = asm.splits.get(&(side, edge)) else {
        return (EKey::Orig(side, edge), [a, b]);
    };
    let j = table.partition_point(|(s, _)| *s <= t);
    let low = if j == 0 { a } else { table[j - 1].0 };
    let high = table.get(j).map_or(b, |x| x.0);
    (EKey::Piece(side, edge, j), [low, high])
}

fn curve_of(asm: &Assembler<'_>, key: EKey) -> Result<Curve> {
    let (side, edge, range) = match key {
        EKey::Net(k) => return Ok(asm.net[k].curve.clone()),
        EKey::Orig(side, edge) => (side, edge, asm.src[side].edges[edge].curve.domain()),
        EKey::Piece(side, edge, j) => {
            let table = &asm.splits[&(side, edge)];
            let [a, b] = asm.src[side].edges[edge].curve.domain();
            let low = if j == 0 { a } else { table[j - 1].0 };
            (side, edge, [low, table.get(j).map_or(b, |x| x.0)])
        }
    };
    let whole = &asm.src[side].edges[edge].curve;
    Ok(crate::uv_regions::normalized(
        whole.trim(range[0], range[1])?,
    ))
}

/// Whether a trim curve still follows an edge when another curve takes its place.
fn paced(
    surface: &nurbs_core::surface::Surface,
    pcurve: &Curve,
    curve: &Curve,
    near: f64,
) -> Result<bool> {
    let [a, b] = curve.domain();
    for i in 1..8 {
        let t = f64::from(i) / 8.;
        let uv = crate::uv_regions::pcurve_point(pcurve, t)?;
        let p = surface.evaluate(uv[0], uv[1])?.point;
        let q = curve.evaluate(a + (b - a) * t)?.point;
        if (0..3).any(|k| (p[k] - q[k]).abs() > 0.1 * near) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Find the stretches of edges that lie on faces of the other solid.
pub(super) fn stretches(
    work: &Work<'_>,
    asm: &Assembler<'_>,
    contacts: &Contacts,
    guard: &mut BudgetGuard,
) -> Result<Stretches> {
    let mut out = Stretches::default();
    for &(side, e, g) in &contacts.lying {
        let curve = &work.models[side].edges[e].curve;
        let other = work.models[1 - side];
        let site = &work.sites[1 - side][g];
        let [a, b] = curve.domain();
        let mut marks = vec![a];
        if let Some(table) = asm.splits.get(&(side, e)) {
            marks.extend(table.iter().map(|x| x.0));
        }
        marks.push(b);
        for w in marks.windows(2) {
            let t = w[0].midpoint(w[1]);
            let (key, _) = key_of(asm, side, e, t);
            let p = piece_of(curve, t)?;
            let ends = [w[0], w[1]].map(|t| asm.vkey_at(side, e, t).map(|k| asm.chart_key(k)));
            let [from, to] = ends;
            let ends = [from?, to?];
            let mut twin = None;
            for c in boundary(other, g) {
                let edge = &other.edges[c.edge];
                if edge.degenerate {
                    continue;
                }
                let (s, far) = nearest(&edge.curve, p)?;
                if far <= work.snap {
                    let along = dot(heading(curve, t)?, heading(&edge.curve, s)?);
                    twin = Some((key_of(asm, 1 - side, c.edge, s), c.edge, along < 0.));
                    break;
                }
            }
            if let Some(((theirs, range), edge, turned)) = twin {
                let [i, j] = range.map(|t| asm.vkey_at(1 - side, edge, t));
                let mut same = [asm.chart_key(i?), asm.chart_key(j?)];
                if turned {
                    same.reverse();
                }
                if same != ends {
                    return Err(unsupported("Two edges run together only in part"));
                }
                out.touching.extend([key, theirs]);
                let (first, second) = if side == 0 {
                    (key, theirs)
                } else {
                    (theirs, key)
                };
                out.twin.insert(second, (first, turned));
                continue;
            }
            // The part of the edge beyond the ends of the carrier.
            if !site.meets(p, p, work.snap) {
                continue;
            }
            let start = site.near(p)?;
            let uv = match site.carrier.foot(p, [0.; 3], start) {
                Ok([uv, _]) => uv,
                Err(_) if site.carrier.is_plane() => continue,
                // Beyond the end of the surface, on the figure it lies on.
                Err(_) if site.closest(p)?.1 > work.snap => continue,
                Err(e) => return Err(e),
            };
            match site.holds(uv)? {
                Some(false) => continue,
                Some(true) => {}
                None => {
                    return Err(unsupported(
                        "An edge runs beside an edge of the other solid",
                    ));
                }
            }
            out.touching.insert(key);
            let list = out.inside.entry((1 - side, g)).or_default();
            if list.iter().any(|x| x.1 == key) {
                continue;
            }
            let whole = curve_of(asm, key)?;
            let tolerance = work.snap;
            let pcurve = arcs::lay(&site.carrier, &whole, uv, tolerance, guard)?;
            let n = pcurve.control_points.len();
            let tips =
                [&pcurve.control_points[0], &pcurve.control_points[n - 1]].map(|p| [p[0], p[1]]);
            list.push((ends, key, pcurve, tips));
        }
    }
    Ok(out)
}

/// Pieces of the boundary of a divided face.
type Pieces = BTreeMap<(usize, usize), Vec<Piece>>;

/// All parts of all faces with their places.
pub(super) struct Divided {
    pieces: Pieces,
    parts: Vec<Part>,
}

pub(super) fn divided(
    work: &Work<'_>,
    asm: &Assembler<'_>,
    cuts: &BTreeMap<(usize, usize), Vec<(usize, Curve)>>,
    found: &[Found],
    contacts: &Contacts,
    sides: Range<usize>,
    guard: &mut BudgetGuard,
) -> Result<Divided> {
    let stretches = stretches(work, asm, contacts, guard)?;
    let mut all = Pieces::new();
    let mut parts: Vec<Part> = Vec::new();
    for side in sides.clone() {
        for face in 0..work.models[side].faces.len() {
            let site = &work.sites[side][face];
            let mut chart = ChartVertices::default();
            let mut pieces = Vec::new();
            for wire in asm.boundary_loops(side, face)? {
                for (from, to, mut pcurve, mut key, mut reversed) in wire {
                    if let Some(&(twin, turned)) = stretches.twin.get(&key) {
                        let mut curve = curve_of(asm, twin)?;
                        if reversed ^ turned {
                            curve = curve.reverse()?;
                        }
                        // The twin may run along the same line at another pace.
                        if !paced(
                            &work.models[side].faces[face].surface,
                            &pcurve,
                            &curve,
                            work.snap,
                        )? {
                            let at = crate::uv_regions::pcurve_point(&pcurve, 0.5)?;
                            let old = pcurve;
                            pcurve = arcs::lay(&site.carrier, &curve, at, work.snap, guard)?;
                            let n = pcurve.control_points.len();
                            pcurve.control_points[0] = old.control_points[0].clone();
                            pcurve.control_points[n - 1] =
                                old.control_points[old.control_points.len() - 1].clone();
                        }
                        key = twin;
                        reversed ^= turned;
                    }
                    site.settle(&mut pcurve);
                    let ends = [(from, 0.), (to, 1.)];
                    let [i, j] = ends.map(|(key, t)| -> Result<usize> {
                        let uv = crate::uv_regions::pcurve_point(&pcurve, t)?;
                        Ok(chart.index(asm.chart_key(key), uv))
                    });
                    pieces.push(Piece {
                        ends: [i?, j?],
                        pcurve,
                        key,
                        reversed,
                        both: false,
                        arc: None,
                    });
                }
            }
            for (k, pcurve) in cuts.get(&(side, face)).into_iter().flatten() {
                let mut ends = [0; 2];
                for (slot, end) in ends.iter_mut().enumerate() {
                    let key = asm.chart_key(asm.net[*k].ends[slot]);
                    *end = chart.near(key, found[*k].uv[slot][side], &site.carrier)?;
                }
                pieces.push(Piece {
                    ends,
                    pcurve: pcurve.clone(),
                    key: EKey::Net(*k),
                    reversed: false,
                    both: true,
                    arc: Some(*k),
                });
            }
            for (ends, key, pcurve, tips) in
                (stretches.inside.get(&(side, face)).into_iter()).flatten()
            {
                let [i, j] = [0, 1].map(|k| chart.near(ends[k], tips[k], &site.carrier));
                let mut pcurve = pcurve.clone();
                site.settle(&mut pcurve);
                pieces.push(Piece {
                    ends: [i?, j?],
                    pcurve,
                    key: *key,
                    reversed: false,
                    both: true,
                    arc: None,
                });
            }
            // A stretch joins its chart vertices exactly.
            for piece in &mut pieces {
                let n = piece.pcurve.control_points.len();
                if piece.both {
                    piece.pcurve.control_points[0] = chart.uvs[piece.ends[0]].to_vec();
                    piece.pcurve.control_points[n - 1] = chart.uvs[piece.ends[1]].to_vec();
                }
            }
            let partners = Work::partners(contacts, side, face);
            let regions = divide(&pieces, chart.len(), guard)
                .map_err(|e| Error::new(e.code, format!("{} (face {face})", e.message)))?;
            for region in regions {
                let mut place = on_partner(work, (side, face), &partners, &region)?;
                if place.is_none() {
                    place = beside(work, (side, face), &pieces, &region, found)?;
                }
                parts.push(Part {
                    side,
                    face,
                    region,
                    place,
                });
            }
            all.insert((side, face), pieces);
        }
    }
    if sides.len() == 2 {
        spread(work, &all, &stretches.touching, &mut parts)?;
    }
    Ok(Divided { pieces: all, parts })
}

fn on_partner(
    work: &Work<'_>,
    (side, face): (usize, usize),
    partners: &[(usize, bool)],
    region: &Region,
) -> Result<Option<Place>> {
    if partners.is_empty() {
        return Ok(None);
    }
    let p = work.sites[side][face].carrier.point(region.middle)?;
    for &(g, same) in partners {
        let site = &work.sites[1 - side][g];
        if !site.meets(p, p, work.snap) {
            continue;
        }
        let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], site.near(p)?) else {
            continue;
        };
        if dist(site.carrier.point(uv)?, p) > work.snap {
            continue;
        }
        match site.holds(uv)? {
            Some(true) => {
                return Ok(Some(if same { Place::Same } else { Place::Opposite }));
            }
            Some(false) => {}
            None => return Err(unsupported("A common face has a part too narrow to place")),
        }
    }
    Ok(None)
}

/// The place of a part by the other face along the sections that bound it.
fn beside(
    work: &Work<'_>,
    (side, face): (usize, usize),
    pieces: &[Piece],
    region: &Region,
    found: &[Found],
) -> Result<Option<Place>> {
    let mut place = None;
    for &(i, forward) in std::iter::once(&region.outer)
        .chain(&region.holes)
        .flatten()
    {
        let Some(k) = pieces[i].arc else { continue };
        let f = &found[k];
        // Where both faces have one tangent plane neither side is inside.
        let half = f.spots.len() / 2;
        let nearest = (f.spots.iter().enumerate())
            .filter(|(_, s)| !s.touch)
            .min_by_key(|(i, _)| i.abs_diff(half));
        let Some((_, &spot)) = nearest else { continue };
        let along = if forward {
            spot.along
        } else {
            scale(spot.along, -1.)
        };
        let [_, du, dv] = work.sites[side][face].carrier.jet(spot.uv[side])?;
        let into = cross(cross(du, dv), along);
        let other = 1 - side;
        let outward = work.sites[other][f.faces[other]].outward(spot.uv[other])?;
        let here = if dot(into, outward) < 0. {
            Place::Inside
        } else {
            Place::Outside
        };
        if place.is_some_and(|old| old != here) {
            return Err(unsupported(format!(
                "A part of face {face} lies on both sides of the other solid"
            )));
        }
        place = Some(here);
    }
    Ok(place)
}

/// An edge that meets nothing keeps both its faces on one side of the other
/// solid.
fn spread(
    work: &Work<'_>,
    all: &Pieces,
    touching: &BTreeSet<EKey>,
    parts: &mut [Part],
) -> Result<()> {
    let mut parent: Vec<usize> = (0..parts.len()).collect();
    let mut owner: BTreeMap<EKey, usize> = BTreeMap::new();
    for (i, part) in parts.iter().enumerate() {
        let pieces = &all[&(part.side, part.face)];
        for &(k, _) in std::iter::once(&part.region.outer)
            .chain(&part.region.holes)
            .flatten()
        {
            let key = pieces[k].key;
            // Faces that only share a tip may lie on both sides of a plane through it.
            let tip = match key {
                EKey::Orig(side, e) | EKey::Piece(side, e, _) => {
                    work.models[side].edges[e].degenerate
                }
                EKey::Net(_) => false,
            };
            if pieces[k].both || tip || touching.contains(&key) {
                continue;
            }
            if let Some(&j) = owner.get(&key) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            } else {
                owner.insert(key, i);
            }
        }
    }
    let mut known: BTreeMap<usize, Place> = BTreeMap::new();
    for (i, part) in parts.iter().enumerate() {
        let Some(place) = part.place else { continue };
        let root = find(&mut parent, i);
        if known.insert(root, place).is_some_and(|old| old != place) {
            return Err(unsupported(format!(
                "The place of face {} against the other solid is contradictory",
                part.face
            )));
        }
    }
    for (i, part) in parts.iter_mut().enumerate() {
        let root = find(&mut parent, i);
        let place = match known.get(&root) {
            Some(place) => *place,
            None => {
                let site = &work.sites[part.side][part.face];
                let p = site.carrier.point(part.region.middle)?;
                let inside = work.inside(part.side, p)?;
                let place = if inside {
                    Place::Inside
                } else {
                    Place::Outside
                };
                known.insert(root, place);
                place
            }
        };
        part.place = Some(place);
    }
    Ok(())
}

impl Divided {
    /// Whether the result takes all faces of a solid whole, for both of them; none
    /// when it takes a part.
    pub(super) fn whole(&self, operation: &str) -> Option<[bool; 2]> {
        let mut all = [None; 2];
        for part in &self.parts {
            let kept = part.place?.kept(part.side, operation);
            if *all[part.side].get_or_insert(kept) != kept {
                return None;
            }
        }
        Some([all[0]?, all[1]?])
    }
}

/// The result from the parts it keeps; none when it keeps nothing.
pub(super) fn assemble(
    work: &Work<'_>,
    mut asm: Assembler<'_>,
    Divided { pieces, parts }: Divided,
    operation: &str,
    tolerance: f64,
    limit: f64,
    guard: &mut BudgetGuard,
) -> Result<Option<Model>> {
    // Edges that touch a face without dividing it.
    let mut idle = Vec::new();
    let mut taken = Vec::new();
    let mut probes = Vec::new();
    for part in &parts {
        let (side, face) = (part.side, part.face);
        if !part.place.is_some_and(|p| p.kept(side, operation)) {
            continue;
        }
        let pieces = &pieces[&(side, face)];
        let (outer, holes) = wires(&mut asm, pieces, &part.region)?;
        let reversed = face_reversed(asm.src[side], face);
        let touching = part.region.idle.iter();
        idle.extend(touching.map(|&i| (taken.len(), pieces[i].key)));
        taken.push((side, reversed ^ asm.flip[side]));
        asm.emit_face(side, face, reversed, outer, holes, None)?;
        let site = &work.sites[side][face];
        let out = site.outward(part.region.middle)?;
        let turned = side == 1 && operation == "difference";
        probes.push(Probe {
            point: site.carrier.point(part.region.middle)?,
            outward: if turned { scale(out, -1.) } else { out },
        });
    }
    if taken.is_empty() {
        return Ok(None);
    }
    let mut changed: BTreeSet<usize> = asm.changed_edges().collect();
    let mut seams = twofold::part(&mut asm, &taken, operation)?;
    for seam in &seams {
        if let Seam::Copies(edge, copy) = *seam
            && changed.contains(&edge)
        {
            changed.insert(copy);
        }
    }
    let used = |key| asm.known_edge(key);
    seams.extend((idle.iter()).filter_map(|&(face, key)| {
        let edge = used(key)?;
        Some(Seam::Touch { face, edge })
    }));
    let mut model = asm.shells(limit)?;
    group(&mut model, &probes, tolerance, &work.models)?;
    twofold::settle(&model, &seams)?;
    model.tolerance_mm = tolerance;
    proved(model, &changed, limit, guard).map(Some)
}

/// A model with the least tolerance that its new edges keep.
fn proved(
    mut model: Model,
    changed: &BTreeSet<usize>,
    limit: f64,
    guard: &mut BudgetGuard,
) -> Result<Model> {
    let mut last = unsupported("Nothing of the solids is left");
    let mut at = model.tolerance_mm;
    while at <= limit * (1. + 1e-12) {
        model.tolerance_mm = at;
        match certify(&model, changed, None, at, guard).and_then(|_| model.validate()) {
            Ok(_) => return Ok(model),
            Err(e) => last = e,
        }
        at *= 2.;
    }
    Err(last)
}

type Wires = (Vec<Coedge>, Vec<Vec<Coedge>>);

fn wires(asm: &mut Assembler<'_>, pieces: &[Piece], region: &Region) -> Result<Wires> {
    let mut wire = |walk: &Walk| -> Result<Vec<Coedge>> {
        walk.iter()
            .map(|&(i, forward)| {
                let piece = &pieces[i];
                let edge = asm.edge(piece.key)?;
                Ok(if forward {
                    Coedge::new(edge, piece.reversed, piece.pcurve.clone())
                } else {
                    Coedge::new(edge, !piece.reversed, piece.pcurve.reverse()?)
                })
            })
            .collect()
    };
    let outer = wire(&region.outer)?;
    let holes = region.holes.iter().map(wire).collect::<Result<_>>()?;
    Ok((outer, holes))
}

/// The model with one face in the parts found on it alone; the other faces take over the
/// new corners on their edges.
pub(super) fn divided_face<'m>(
    mut asm: Assembler<'m>,
    Divided { pieces, parts }: &Divided,
    model: &'m Model,
    face: usize,
    limit: f64,
    guard: &mut BudgetGuard,
) -> Result<Model> {
    asm.src[0] = model;
    let mut now = Vec::new();
    for f in 0..model.faces.len() {
        let from = asm.faces.len();
        if f == face {
            for part in parts {
                let (outer, holes) = wires(&mut asm, &pieces[&(0, 0)], &part.region)?;
                asm.emit_face(0, f, false, outer, holes, None)?;
            }
        } else {
            asm.emit_whole(0, f, false)?;
        }
        now.push(from..asm.faces.len());
    }
    let changed = asm.changed_edges().collect();
    let mut out = model.clone();
    (out.vertices, out.edges) = (asm.vertices, asm.edges);
    (out.loops, out.faces) = (asm.loops, asm.faces);
    for shell in &mut out.shells {
        let uses = shell.faces.iter().flat_map(|u| {
            let reversed = u.reversed;
            now[u.face]
                .clone()
                .map(move |face| FaceUse { face, reversed })
        });
        shell.faces = uses.collect();
    }
    out.inherit_topology_ids(&[model]);
    proved(out, &changed, limit, guard)
}
