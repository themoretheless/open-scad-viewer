//! Put a face on any other surface. Its neighbours keep their carriers, and
//! are continued or trimmed: edges leading away from the face end where they
//! meet the new surface, its own edges become sections of the two carriers.
use super::carry::class_name;
use super::section::{Carrier, Section, Station, closed, domains, seam_away, widen};
use super::*;
use nurbs_core::curve_extension::{Continuity, End, extend_curve_to_parameter};

/// How much of an edge may be added past its end while looking for the surface.
const REACH: [f64; 4] = [2., 1., 0.4, 0.1];
/// Sections are fitted closer than the model tolerance.
const FIT_SHARE: f64 = 0.25;
/// Shares of the parameters of a face that new trims may be apart where they
/// meet; the agreement with the edges is proved after they are joined.
const JOINT_SLACK: f64 = 1e-4;

fn refused(message: String) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

pub(super) fn wires(face: &crate::Face) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(face.outer).chain(face.holes.iter().copied())
}

/// The boundary of the face: every edge with the use of its neighbour.
struct Rim {
    edge: usize,
    /// Face, loop and coedge of the neighbour.
    beside: [usize; 3],
    vertices: [usize; 2],
}

struct Reprojection<'a> {
    source: &'a Model,
    face: usize,
    target: Carrier,
    tolerance: f64,
    rims: Vec<Rim>,
    /// Neighbour carriers with room around them.
    beside: BTreeMap<usize, Carrier>,
    moved: Places,
    /// New ends of the edges leading away, as shares of the old edge.
    shares: BTreeMap<usize, [f64; 2]>,
}

pub(super) fn reproject(
    source: &Model,
    face: usize,
    target: &Surface,
    budget: &Budget,
    guard: &mut BudgetGuard,
) -> Result<Replacement> {
    let mut work = Reprojection::new(source, face, target)?;
    work.vertices(guard)?;
    let mut staged = source.clone();
    let mut touched = leading_away(source, &mut staged, &work.shares, &work.moved, guard)?;
    let mut new_uses = BTreeMap::new();
    for rim in &work.rims {
        let [curve, own, other] = work.section(rim, guard)?;
        staged.edges[rim.edge].curve = curve;
        let [f, wire, slot] = rim.beside;
        touched.insert(f);
        set_use(&mut staged, wire, slot, other)?;
        new_uses.insert(rim.edge, own);
    }
    for (&v, &(point, _)) in &work.moved {
        staged.vertices[v].point = point;
    }
    for f in touched {
        staged.faces[f].surface = room_for(&staged, f, None, f)?;
    }
    work.place(&mut staged, new_uses)?;
    let changed = work
        .rims
        .iter()
        .map(|r| r.edge)
        .chain(work.shares.keys().copied())
        .collect();
    let tally = certify(&staged, &changed, Some(face), work.tolerance, guard)?;
    let class = classify_surface(target, source.tolerance_mm.max(1e-7), budget)?.class;
    Ok(Replacement {
        staged,
        target_kind: class_name(class),
        retrimmed_vertices: work.moved.len(),
        reauthored_edges: work.rims.len() + work.shares.len(),
        tally,
    })
}

/// A pcurve in the direction of the edge becomes the one of a coedge.
pub(crate) fn set_use(staged: &mut Model, wire: usize, slot: usize, along: Curve) -> Result<()> {
    let old = &mut staged.loops[wire].coedges[slot];
    let pcurve = if old.reversed {
        along.reverse()?
    } else {
        along
    };
    *old = brep_topology::Coedge::new(old.edge, old.reversed, pcurve);
    Ok(())
}

/// New trims of a face are found one by one. Let the ends of neighbouring ones
/// be the same point again and take back what rounding put beyond a seam.
pub(crate) fn settle(staged: &mut Model, face: usize, renewed: &BTreeSet<usize>) {
    let closed = closed(&staged.faces[face].surface);
    let clock = domains(&staged.faces[face].surface);
    let loops: Vec<usize> = wires(&staged.faces[face]).collect();
    for wire in loops {
        let uses = &mut staged.loops[wire].coedges;
        for p in (uses.iter_mut()).flat_map(|c| &mut c.pcurve.control_points) {
            for axis in 0..2 {
                let [a, b] = clock[axis];
                let inside = p[axis].clamp(a, b);
                if closed[axis] && (p[axis] - inside).abs() <= PCURVE_DOMAIN_SLACK * (b - a) {
                    p[axis] = inside;
                }
            }
        }
        for i in 0..uses.len() {
            let j = (i + 1) % uses.len();
            let fresh = |k: usize| renewed.contains(&uses[k].edge);
            if i == j || !(fresh(i) || fresh(j)) {
                continue;
            }
            let ends = [&uses[i], &uses[j]].map(|c| &c.pcurve.control_points);
            let (Some(end), Some(start)) = (ends[0].last(), ends[1].first()) else {
                continue;
            };
            let apart = |k: usize| (end[k] - start[k]).abs() / (clock[k][1] - clock[k][0]);
            if apart(0).max(apart(1)) > JOINT_SLACK {
                continue;
            }
            let joint = if fresh(i) { end } else { start }.clone();
            if let Some(p) = uses[i].pcurve.control_points.last_mut() {
                p.clone_from(&joint);
            }
            uses[j].pcurve.control_points[0] = joint;
        }
    }
}

/// The surface of a face continued to all its trims.
pub(crate) fn room_for(
    staged: &Model,
    face: usize,
    surface: Option<&Surface>,
    named: usize,
) -> Result<Surface> {
    let record = &staged.faces[face];
    let mut surface = surface.unwrap_or(&record.surface).clone();
    let closed = closed(&surface);
    for axis in 0..2 {
        let clock = domains(&surface)[axis];
        let mut reach = clock;
        for p in wires(record)
            .flat_map(|w| &staged.loops[w].coedges)
            .flat_map(|c| &c.pcurve.control_points)
        {
            reach = [reach[0].min(p[axis]), reach[1].max(p[axis])];
        }
        if reach == clock {
            continue;
        }
        if closed[axis] {
            return Err(refused(format!(
                "Face {named} would need a surface beyond its own seam"
            )));
        }
        surface = widen(&surface, axis, reach)?;
    }
    Ok(surface)
}

/// The part of a curve between two shares of its length in parameters, which
/// may lie past its ends.
pub(crate) fn stretch(curve: &Curve, shares: [f64; 2]) -> Result<Curve> {
    let [a, b] = curve.domain();
    let target = shares.map(|s| {
        if s == 0. {
            a
        } else if s == 1. {
            b
        } else {
            a + (b - a) * s
        }
    });
    let mut out = curve.clone();
    if target[0] < a {
        out = extend_curve_to_parameter(&out, End::Start, target[0], Continuity::C2)?.curve;
    }
    if target[1] > b {
        out = extend_curve_to_parameter(&out, End::Stop, target[1], Continuity::C2)?.curve;
    }
    if out.domain() == target {
        Ok(out)
    } else {
        out.trim(target[0], target[1])
    }
}

/// Shares of an edge by which it may grow; a straight one also by more.
pub(super) fn reaches(curve: &Curve, far: f64) -> impl Iterator<Item = f64> + use<> {
    let farther = (far > 1. && curve.control_points.len() == 2).then_some(2. * far);
    REACH.into_iter().chain(farther)
}

/// Follow one edge past its end, or back, to a surface: its share there and
/// the parameters on the surface.
pub(super) fn reach(
    curve: &Curve,
    end: usize,
    target: &Carrier,
    far: f64,
) -> Result<Option<(f64, [f64; 2])>> {
    let [a, b] = curve.domain();
    let start = [a, b][end];
    for by in reaches(curve, far) {
        let Ok(long) = stretch(curve, if end == 0 { [-by, 1.] } else { [0., 1. + by] }) else {
            continue;
        };
        if let Some((t, uv)) = target.meet(&long, start)? {
            let share = if t == start {
                end as f64
            } else {
                (t - a) / (b - a)
            };
            return Ok(Some((share, uv)));
        }
    }
    Ok(None)
}

/// A pcurve that was only close to its edge leaves the edge when both are continued. Then
/// find it anew on the surface.
fn follow(
    surface: &Surface,
    old: &brep_topology::Coedge<Curve>,
    longer: Curve,
    curve: &Curve,
    tolerance: f64,
    guard: &mut BudgetGuard,
) -> Result<Curve> {
    let carrier = Carrier::new(surface)?;
    let ([a, b], [c, d]) = (curve.domain(), longer.domain());
    let mut off = 0f64;
    for i in 0..=16 {
        guard.tick()?;
        let share = f64::from(i) / 16.;
        let q = curve.evaluate((a + (b - a) * share).min(b))?.point;
        let along = if old.reversed { 1. - share } else { share };
        let uv = longer.evaluate((c + (d - c) * along).min(d))?.point;
        off = off.max(dist(carrier.point([uv[0], uv[1]])?, [q[0], q[1], q[2]]));
    }
    if off <= tolerance {
        return Ok(longer);
    }
    let own = old.pcurve.domain();
    let stations = (0..=8)
        .map(|i| {
            let share = f64::from(i) / 8.;
            let uv = old
                .pcurve
                .evaluate((own[0] + (own[1] - own[0]) * share).min(own[1]))?
                .point;
            // The old part has the same parameters on the longer curves.
            let along = (own[0] + (own[1] - own[0]) * share - c) / (d - c);
            let along = if old.reversed { 1. - along } else { along };
            let t = (a + (b - a) * along).clamp(a, b);
            Ok(Station {
                t,
                uv: [[uv[0], uv[1]]; 2],
            })
        })
        .collect::<Result<_>>()?;
    let section = Section {
        carriers: [&carrier; 2],
        old: curve,
        shift: [[0.; 3]; 2],
        common: [0.; 3],
        stations,
        touches: Vec::new(),
    };
    let found = section.pcurve(curve, 0, tolerance * 0.25, guard)?;
    if old.reversed {
        found.reverse()
    } else {
        Ok(found)
    }
}

/// New places of vertices, with their parameters on a new carrier.
pub(crate) type Places = BTreeMap<usize, ([f64; 3], [f64; 2])>;

/// Shorten or continue the edges that led to the old corners. Gives the faces
/// they lie on.
pub(crate) fn leading_away(
    source: &Model,
    staged: &mut Model,
    shares: &BTreeMap<usize, [f64; 2]>,
    moved: &Places,
    guard: &mut BudgetGuard,
) -> Result<BTreeSet<usize>> {
    for (&e, &part) in shares {
        let mut curve = stretch(&source.edges[e].curve, part)?;
        let last = curve.control_points.len() - 1;
        for (end, slot) in [(0, 0), (1, last)] {
            if part[end] != end as f64 {
                let v = source.edges[e].vertices[end];
                curve.control_points[slot] = moved[&v].0.to_vec();
            }
        }
        staged.edges[e].curve = curve;
    }
    let mut touched = BTreeSet::new();
    for (f, record) in source.faces.iter().enumerate() {
        for wire in wires(record) {
            for (slot, coedge) in source.loops[wire].coedges.iter().enumerate() {
                let Some(&[low, high]) = shares.get(&coedge.edge) else {
                    continue;
                };
                guard.tick()?;
                let whole = coedge.trim().is_none_or(|t| {
                    t.pcurve_parameter == coedge.pcurve.domain() && t.periodic_lift == [[0; 2]; 2]
                });
                if !whole {
                    return Err(refused(format!(
                        "Edge {} uses a part of its curve on face {f}",
                        coedge.edge
                    )));
                }
                let part = if coedge.reversed {
                    [1. - high, 1. - low]
                } else {
                    [low, high]
                };
                let pcurve = stretch(&coedge.pcurve, part)?;
                let curve = &staged.edges[coedge.edge].curve;
                let longer = curve.control_points.len() > 2 && (low < 0. || high > 1.);
                let pcurve = if longer {
                    let fine = source.tolerance_mm;
                    follow(&record.surface, coedge, pcurve, curve, fine, guard)?
                } else {
                    pcurve
                };
                staged.loops[wire].coedges[slot] =
                    brep_topology::Coedge::new(coedge.edge, coedge.reversed, pcurve);
                touched.insert(f);
            }
        }
    }
    Ok(touched)
}

impl<'a> Reprojection<'a> {
    fn new(source: &'a Model, face: usize, target: &Surface) -> Result<Self> {
        let mut uses: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
        for (f, record) in source.faces.iter().enumerate() {
            for wire in wires(record) {
                for (slot, coedge) in source.loops[wire].coedges.iter().enumerate() {
                    uses.entry(coedge.edge).or_default().push([f, wire, slot]);
                }
            }
        }
        let mut rims = Vec::new();
        for wire in wires(&source.faces[face]) {
            for coedge in &source.loops[wire].coedges {
                let edge = coedge.edge;
                let beside: Vec<_> = uses[&edge]
                    .iter()
                    .filter(|u| u[0] != face)
                    .copied()
                    .collect();
                let [beside] = beside[..] else {
                    return Err(refused(format!(
                        "Edge {edge} of the face has {} neighbours instead of one",
                        beside.len()
                    )));
                };
                if source.edges[edge].degenerate {
                    return Err(refused(format!("Edge {edge} of the face is a pole")));
                }
                rims.push(Rim {
                    edge,
                    beside,
                    vertices: source.edges[edge].vertices,
                });
            }
        }
        let beside = rims
            .iter()
            .map(|r| {
                Ok((
                    r.beside[0],
                    Carrier::new(&source.faces[r.beside[0]].surface)?,
                ))
            })
            .collect::<Result<_>>()?;
        let mut near = Vec::new();
        for rim in &rims {
            let sampler = CurveSampler::new(&source.edges[rim.edge].curve)?;
            for i in 0..8 {
                near.push(sampler.point_at_fraction3(f64::from(i) / 8.)?);
            }
        }
        Ok(Self {
            source,
            face,
            target: Carrier::new(&seam_away(target, &near)?)?,
            tolerance: source.tolerance_mm * 8.,
            rims,
            beside,
            moved: BTreeMap::new(),
            shares: BTreeMap::new(),
        })
    }

    /// New places of the corners. An edge leading away is followed to the new
    /// surface; a corner without one stays across the edge it belongs to.
    fn vertices(&mut self, guard: &mut BudgetGuard) -> Result<()> {
        let own: BTreeSet<usize> = self.rims.iter().map(|r| r.edge).collect();
        let corners: BTreeSet<usize> = self.rims.iter().flat_map(|r| r.vertices).collect();
        for v in corners {
            guard.tick()?;
            let mut place: Option<([f64; 3], [f64; 2])> = None;
            for (e, edge) in self.source.edges.iter().enumerate() {
                for end in 0..2 {
                    if own.contains(&e) || edge.degenerate || edge.vertices[end] != v {
                        continue;
                    }
                    let (share, uv) =
                        reach(&edge.curve, end, &self.target, 1.)?.ok_or_else(|| {
                            error(
                                REPLACE_OUT_OF_DOMAIN,
                                format!("Edge {e} does not reach the target patch"),
                            )
                        })?;
                    let point = self.target.jet(uv)?[0];
                    match place {
                        Some((first, _)) if dist(first, point) > self.tolerance => {
                            return Err(refused(format!(
                                "Edges meeting at vertex {v} reach the new surface {} mm apart",
                                dist(first, point)
                            )));
                        }
                        Some(_) => {}
                        None => place = Some((point, uv)),
                    }
                    self.shares.entry(e).or_insert([0., 1.])[end] = share;
                }
            }
            let place = match place {
                Some(place) => place,
                None => self.across(v)?,
            };
            self.moved.insert(v, place);
        }
        for (e, [low, high]) in &self.shares {
            if low >= high {
                return Err(refused(format!(
                    "Edge {e} would disappear under the new surface"
                )));
            }
        }
        Ok(())
    }

    fn across(&self, v: usize) -> Result<([f64; 3], [f64; 2])> {
        let missing = || refused(format!("Vertex {v} has no place on the new surface"));
        let rim = self
            .rims
            .iter()
            .find(|r| r.vertices.contains(&v))
            .ok_or_else(missing)?;
        let end = usize::from(rim.vertices[0] != v);
        let mut section = self.between(rim, [[0.; 3]; 2])?;
        let point = self.source.vertices[v].point;
        let start = [self.target.near(point)?, self.old_uv(rim, end)?];
        let (place, _) = section.station(section.old.domain()[end], Some(start))?;
        Ok((place, section.stations[0].uv[0]))
    }

    fn between(&self, rim: &Rim, shift: [[f64; 3]; 2]) -> Result<Section<'_>> {
        Ok(Section {
            carriers: [&self.target, &self.beside[&rim.beside[0]]],
            old: &self.source.edges[rim.edge].curve,
            shift,
            common: [0.; 3],
            stations: Vec::new(),
            touches: Vec::new(),
        })
    }

    /// Where the old edge starts or ends in the parameters of its neighbour.
    fn old_uv(&self, rim: &Rim, end: usize) -> Result<[f64; 2]> {
        let [_, wire, slot] = rim.beside;
        let coedge = &self.source.loops[wire].coedges[slot];
        let point = self.source.coedge_uv_sampler(coedge)?;
        point(if coedge.reversed {
            1. - end as f64
        } else {
            end as f64
        })
    }

    /// The new edge and its two pcurves, all in the direction of the old one.
    fn section(&self, rim: &Rim, guard: &mut BudgetGuard) -> Result<[Curve; 3]> {
        let named = |e: Error| error(e.code, format!("Edge {}: {}", rim.edge, e.message));
        let ends = rim.vertices.map(|v| self.moved[&v]);
        let shift = [0, 1].map(|i| sub(ends[i].0, self.source.vertices[rim.vertices[i]].point));
        let mut section = self.between(rim, shift)?;
        section
            .walk([ends[0].1, self.old_uv(rim, 0)?], guard)
            .map_err(named)?;
        // The walk must arrive at the corner, not at another point beside it.
        let last = section.stations[section.stations.len() - 1].uv[0];
        let arrived = self.target.jet(last)?[0];
        if dist(arrived, ends[1].0) > self.tolerance {
            return Err(refused(format!(
                "Edge {} does not lead to its other end on the new surface",
                rim.edge
            )));
        }
        let native = self.target.native;
        for uv in section.stations.iter().map(|s| s.uv[0]) {
            let outside = |k: usize| {
                let slack = PCURVE_DOMAIN_SLACK * (native[k][1] - native[k][0]);
                uv[k] < native[k][0] - slack || uv[k] > native[k][1] + slack
            };
            if outside(0) || outside(1) {
                return Err(error(
                    REPLACE_OUT_OF_DOMAIN,
                    format!("Edge {} leaves the target patch (uv {uv:?})", rim.edge),
                ));
            }
        }
        let fine = self.source.tolerance_mm * FIT_SHARE;
        let curve = section
            .curve(ends.map(|e| e.0), fine, guard)
            .map_err(named)?;
        let [own, other] =
            [0, 1].map(|side| section.pcurve(&curve, side, fine, guard).map_err(named));
        Ok([curve, own?, other?])
    }

    /// Give the face its new surface, turned to the side the old one faced.
    fn place(&self, staged: &mut Model, uses: BTreeMap<usize, Curve>) -> Result<()> {
        let mut flips = 0.;
        for rim in &self.rims {
            let [_, du, dv] = self.target.jet(self.moved[&rim.vertices[0]].1)?;
            flips += dot(cross(du, dv), self.old_normal(rim)?).signum();
        }
        let turned = flips < 0.;
        let mut surface = self.target_surface()?;
        if turned {
            surface = nurbs_core::surface_edit::transpose(&surface)?;
        }
        for wire in wires(&self.source.faces[self.face]) {
            for slot in 0..self.source.loops[wire].coedges.len() {
                let mut along = uses[&self.source.loops[wire].coedges[slot].edge].clone();
                if turned {
                    for p in &mut along.control_points {
                        p.swap(0, 1);
                    }
                }
                set_use(staged, wire, slot, along)?;
            }
        }
        let surface = room_for(staged, self.face, Some(&surface), self.face)?;
        staged.faces[self.face].surface = surface;
        Ok(())
    }

    /// The new surface without the room added for the search.
    fn target_surface(&self) -> Result<Surface> {
        let [u, v] = self.target.native;
        self.target.surface.trim([u[0], u[1], v[0], v[1]])
    }

    /// Normal of the old face at the start of one of its edges.
    fn old_normal(&self, rim: &Rim) -> Result<[f64; 3]> {
        let record = &self.source.faces[self.face];
        for wire in wires(record) {
            for coedge in &self.source.loops[wire].coedges {
                if coedge.edge == rim.edge {
                    let point = self.source.coedge_uv_sampler(coedge)?;
                    let [u, v] = point(if coedge.reversed { 1. } else { 0. })?;
                    let value = record.surface.evaluate(u, v)?;
                    return value.unit_normal().ok_or_else(|| {
                        refused(format!(
                            "Face {} has no normal at edge {}",
                            self.face, rim.edge
                        ))
                    });
                }
            }
        }
        Err(refused(format!(
            "Edge {} is not on face {}",
            rim.edge, self.face
        )))
    }
}

/// Prove every use of the changed edges. The record is about those of `own`.
pub(crate) fn certify(
    staged: &Model,
    changed: &BTreeSet<usize>,
    own: Option<usize>,
    tolerance: f64,
    guard: &mut BudgetGuard,
) -> Result<PcurveTally> {
    let mut tally = PcurveTally {
        rounded_uv_poles: None,
        recomputed: 0,
        correspondences: Vec::new(),
        max_residual: 0.,
    };
    for (f, record) in staged.faces.iter().enumerate() {
        let mut sampler = None;
        for coedge in wires(record).flat_map(|w| &staged.loops[w].coedges) {
            if !changed.contains(&coedge.edge) {
                continue;
            }
            guard.tick()?;
            tally.recomputed += 1;
            let sampler = match &mut sampler {
                Some(ready) => ready,
                empty => empty.insert(SurfaceRefSampler::new(&record.surface)?),
            };
            let proof = certify_edge(&staged.edges, coedge, (&record.surface, sampler), tolerance)?;
            if own == Some(f) {
                tally.max_residual = tally.max_residual.max(proof.max_residual_mm);
                tally.correspondences.push(proof);
            }
        }
    }
    Ok(tally)
}
