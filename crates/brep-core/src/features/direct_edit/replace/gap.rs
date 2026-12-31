//! Bring the two sides of a gap between free edges onto one curve. The faces
//! are continued until they meet; where they are parts of one smooth surface,
//! one of the two edges stays and the other face is continued up to it. The
//! incidence of the model does not change here: afterwards both edges lie on
//! each other and ordinary sewing, with its own proofs, joins them.
use super::reproject::{Places, certify, leading_away, reach, room_for, set_use, wires};
use super::section::{Carrier, Section, Station};
use super::*;
use std::collections::btree_map::Entry;

const FIT_SHARE: f64 = 0.25;
/// Sine of the angle below which two faces continue each other.
const SMOOTH: f64 = 0.02;
/// The same where a bent surface may turn on its way across the gap.
const BENT: f64 = 0.5;
const SAMPLES: usize = 32;

fn refused(message: impl Into<String>) -> Error {
    error(SUPPRESS_UNSUPPORTED, message)
}

/// Two free edges across a gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in super::super) struct Gap {
    pub(in super::super) edges: [usize; 2],
    /// The second edge starts where the first one ends.
    pub(in super::super) opposite: bool,
}

/// The gap that could not be closed, when one is to blame.
pub(in super::super) type Failure = (Option<usize>, Error);

type V3 = [f64; 3];
type Use = [usize; 3];

struct Side {
    gap: Gap,
    uses: [Use; 2],
    /// Which edge stays where it is, on faces that continue each other.
    kept: Option<usize>,
}

struct Meeting<'a> {
    source: &'a Model,
    sides: Vec<Side>,
    carriers: BTreeMap<usize, Carrier>,
    /// The vertices that become one, by the lowest of them.
    clusters: BTreeMap<usize, BTreeSet<usize>>,
    root: BTreeMap<usize, usize>,
    tolerance: f64,
}

/// A flat piece about a point, that reaches out to each side by the vectors.
fn plane(at: V3, u: V3, v: V3) -> Result<Carrier> {
    let pole = |a: f64, b: f64| (0..3).map(|k| at[k] + a * u[k] + b * v[k]).collect();
    Carrier::new(&Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![pole(-1., -1.), pole(-1., 1.)],
            vec![pole(1., -1.), pole(1., 1.)],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    })
}

fn single_use(model: &Model, edge: usize) -> Result<Use> {
    let mut found = Vec::new();
    for (f, record) in model.faces.iter().enumerate() {
        for wire in wires(record) {
            for (slot, coedge) in model.loops[wire].coedges.iter().enumerate() {
                if coedge.edge == edge {
                    found.push([f, wire, slot]);
                }
            }
        }
    }
    let [only] = found[..] else {
        return Err(refused(format!("Edge {edge} is not a free edge")));
    };
    Ok(only)
}

/// Move the edges of all gaps, and the edges that end at them, to their common
/// places. No point moves further than `reach_mm`.
pub(in super::super) fn meet(
    source: &Model,
    gaps: &[Gap],
    reach_mm: f64,
    guard: &mut BudgetGuard,
) -> std::result::Result<Model, Failure> {
    Meeting::new(source, gaps)?.close(reach_mm, guard)
}

impl<'a> Meeting<'a> {
    fn new(source: &'a Model, gaps: &[Gap]) -> std::result::Result<Self, Failure> {
        let mut carriers = BTreeMap::new();
        let mut sides = Vec::new();
        let mut parent: BTreeMap<usize, usize> = BTreeMap::new();
        fn top(parent: &mut BTreeMap<usize, usize>, mut v: usize) -> usize {
            while let Some(&next) = parent.get(&v).filter(|&&n| n != v) {
                v = next;
            }
            parent.insert(v, v);
            v
        }
        for (i, gap) in gaps.iter().enumerate() {
            let blame = |e| (Some(i), e);
            let mut uses = [[0; 3]; 2];
            for (use_, &edge) in uses.iter_mut().zip(&gap.edges) {
                *use_ = single_use(source, edge).map_err(blame)?;
                let f = use_[0];
                if let std::collections::btree_map::Entry::Vacant(free) = carriers.entry(f) {
                    let carrier = Carrier::new(&source.faces[f].surface);
                    free.insert(carrier.map_err(blame)?);
                }
            }
            let [a, b] = gap.edges.map(|e| source.edges[e].vertices);
            let across = if gap.opposite { [b[1], b[0]] } else { b };
            for (p, q) in a.into_iter().zip(across) {
                let (p, q) = (top(&mut parent, p), top(&mut parent, q));
                parent.insert(p.max(q), p.min(q));
            }
            let side = Side {
                gap: *gap,
                uses,
                kept: None,
            };
            sides.push(side);
        }
        let vertices: Vec<usize> = parent.keys().copied().collect();
        let mut clusters: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        let mut root = BTreeMap::new();
        for v in vertices {
            let r = top(&mut parent, v);
            clusters.entry(r).or_default().insert(v);
            root.insert(v, r);
        }
        let tolerance = source.tolerance_mm * 8.;
        let mut all = Self {
            source,
            sides,
            carriers,
            clusters,
            root,
            tolerance,
        };
        for i in 0..all.sides.len() {
            all.sides[i].kept = all.kept(i).map_err(|e| (Some(i), e))?;
        }
        Ok(all)
    }

    fn carrier(&self, side: &Side, which: usize) -> &Carrier {
        &self.carriers[&side.uses[which][0]]
    }

    /// Parameters on the face of one edge at a share of that edge.
    fn uv(&self, side: &Side, which: usize, share: f64) -> Result<[f64; 2]> {
        let [_, wire, slot] = side.uses[which];
        let coedge = &self.source.loops[wire].coedges[slot];
        let along = if coedge.reversed { 1. - share } else { share };
        self.source.coedge_uv_sampler(coedge)?(along)
    }

    /// The share of the second edge across from a share of the first one.
    fn across(gap: Gap, share: f64) -> f64 {
        if gap.opposite { 1. - share } else { share }
    }

    /// Faces that cross have their section; of two that continue each other
    /// one keeps its edge, if the other one really leads there.
    fn kept(&self, i: usize) -> Result<Option<usize>> {
        let side = &self.sides[i];
        let mut turn = [f64::INFINITY, 0.];
        for k in 0..=8 {
            let share = f64::from(k) / 8.;
            let normal = |which: usize, share: f64| -> Result<V3> {
                let [_, u, v] = self
                    .carrier(side, which)
                    .jet(self.uv(side, which, share)?)?;
                let n = cross(u, v);
                Ok(mul(n, 1. / norm(n).max(1e-300)))
            };
            let sine = norm(cross(
                normal(0, share)?,
                normal(1, Self::across(side.gap, share))?,
            ));
            turn = [turn[0].min(sine), turn[1].max(sine)];
        }
        if turn[1] > BENT {
            return Ok(None);
        }
        let fine = self.source.tolerance_mm;
        // The same face stays along the whole gap, however it is divided.
        let first = usize::from(side.uses[1][0] < side.uses[0][0]);
        for kept in [first, 1 - first] {
            let curve = CurveSampler::new(&self.source.edges[side.gap.edges[kept]].curve)?;
            let other = self.carrier(side, 1 - kept);
            // Of a face rolled up to its seam the other end is meant.
            let seam = side.uses[0][0] == side.uses[1][0];
            let share = Self::across(side.gap, 0.);
            let mut near = seam.then(|| self.uv(side, 1 - kept, share)).transpose()?;
            let mut on = true;
            for k in 0..=SAMPLES {
                let p = curve.point_at_fraction3(k as f64 / SAMPLES as f64)?;
                let start = near.map_or_else(|| other.near(p), Ok)?;
                match other.foot(p, [0.; 3], start) {
                    Ok([uv, _]) if dist(other.jet(uv)?[0], p) <= fine => near = Some(uv),
                    _ => {
                        on = false;
                        break;
                    }
                }
            }
            if on {
                return Ok(Some(kept));
            }
        }
        if turn[0] > SMOOTH {
            return Ok(None);
        }
        let [a, b] = side.gap.edges;
        let how = if turn[1] <= SMOOTH {
            "nearly parallel"
        } else {
            "partly parallel"
        };
        Err(refused(format!(
            "The faces at free edges {a} and {b} are {how} and do not continue each other"
        )))
    }

    /// Faces with a gap at a cluster, with the vertex of each one there.
    fn around(&self, cluster: usize) -> BTreeMap<usize, usize> {
        let mut faces = BTreeMap::new();
        for side in &self.sides {
            for which in 0..2 {
                for v in self.source.edges[side.gap.edges[which]].vertices {
                    if self.root[&v] == cluster {
                        faces.insert(side.uses[which][0], v);
                    }
                }
            }
        }
        faces
    }

    /// Whose gap to blame for a cluster.
    fn blame(&self, cluster: usize) -> Option<usize> {
        self.sides.iter().position(|side| {
            let ends = side.gap.edges.map(|e| self.source.edges[e].vertices);
            ends.iter().flatten().any(|v| self.root[v] == cluster)
        })
    }

    /// Edges that keep their curve and end where they reach a face across.
    fn corners(&self, guard: &mut BudgetGuard) -> std::result::Result<Corners, Failure> {
        let mut moving = BTreeMap::new();
        for side in &self.sides {
            for (which, &edge) in side.gap.edges.iter().enumerate() {
                // An edge that stays passes over to the face across it.
                let beside = side.kept.map(|_| side.uses[1 - which][0]);
                let keeps = side.kept == Some(which);
                moving.insert(edge, (keeps, beside));
            }
        }
        let mut faces_of: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (f, record) in self.source.faces.iter().enumerate() {
            for coedge in wires(record).flat_map(|w| &self.source.loops[w].coedges) {
                faces_of.entry(coedge.edge).or_default().insert(f);
            }
        }
        let mut corners = Corners::default();
        for (e, edge) in self.source.edges.iter().enumerate() {
            let (keeps, beside) = moving.get(&e).copied().unwrap_or((true, None));
            if !keeps || edge.degenerate {
                continue;
            }
            for end in 0..2 {
                let v = edge.vertices[end];
                let Some(&cluster) = self.root.get(&v) else {
                    continue;
                };
                let blame = |e| (self.blame(cluster), e);
                guard.tick().map_err(|e| (None, e))?;
                let own = &faces_of[&e];
                let curve = &edge.curve;
                let t = curve.domain()[end];
                let run = curve.evaluate(t).map_err(blame)?;
                let run = run.d1.map_or([0.; 3], |d| [d[0], d[1], d[2]]);
                let mut best: Option<(f64, usize)> = None;
                for (f, at) in self.around(cluster) {
                    if own.contains(&f) || beside == Some(f) {
                        continue;
                    }
                    let carrier = &self.carriers[&f];
                    let near = carrier
                        .near(self.source.vertices[at].point)
                        .map_err(blame)?;
                    let [_, du, dv] = carrier.jet(near).map_err(blame)?;
                    let n = cross(du, dv);
                    let steep = dot(n, run).abs() / (norm(n) * norm(run)).max(1e-300);
                    if steep > SMOOTH && best.is_none_or(|(s, _)| steep > s) {
                        best = Some((steep, f));
                    }
                }
                let (share, point) = if let Some((_, f)) = best {
                    let carrier = &self.carriers[&f];
                    let found = reach(curve, end, carrier, 1.).map_err(blame)?;
                    let (share, uv) = found.ok_or_else(|| {
                        blame(refused(format!(
                            "Edge {e} does not reach face {f} across a gap"
                        )))
                    })?;
                    (share, carrier.jet(uv).map_err(blame)?[0])
                } else if let Some(fence) = self.fence(v).map_err(blame)? {
                    let found = reach(curve, end, &fence, 1.).map_err(blame)?;
                    let (share, uv) = found.ok_or_else(|| {
                        blame(refused(format!("Edge {e} does not lead across a gap")))
                    })?;
                    (share, fence.jet(uv).map_err(blame)?[0])
                } else {
                    (end as f64, self.source.vertices[v].point)
                };
                corners.shares.entry(e).or_insert([0., 1.])[end] = share;
                match corners.places.get(&cluster) {
                    Some(first) if dist(*first, point) > self.tolerance => {
                        return Err(blame(refused(format!(
                            "The faces around vertex {v} do not meet in one point ({:.6} mm)",
                            dist(*first, point)
                        ))));
                    }
                    Some(_) => {}
                    None => {
                        corners.places.insert(cluster, point);
                    }
                }
            }
        }
        for &cluster in self.clusters.keys() {
            let blame = |e| (self.blame(cluster), e);
            if let Entry::Vacant(place) = corners.places.entry(cluster) {
                place.insert(self.common(cluster).map_err(blame)?);
            }
        }
        for (e, [low, high]) in &corners.shares {
            if low >= high {
                let at = self.source.edges[*e].vertices[0];
                let cluster = self.root.get(&at).copied().unwrap_or_default();
                return Err((
                    self.blame(cluster),
                    refused(format!("Edge {e} would disappear")),
                ));
            }
        }
        Ok(corners)
    }

    /// The point where all faces around a corner of nothing but gaps meet.
    fn common(&self, cluster: usize) -> Result<V3> {
        let faces: Vec<(usize, usize)> = self.around(cluster).into_iter().collect();
        let mut starts = Vec::new();
        for &(f, v) in &faces {
            let carrier = &self.carriers[&f];
            let near = carrier.near(self.source.vertices[v].point)?;
            let [_, du, dv] = carrier.jet(near)?;
            let n = cross(du, dv);
            starts.push((carrier, near, mul(n, 1. / norm(n).max(1e-300))));
        }
        // Where a boundary was only divided two faces meet: straight across it.
        let across = if faces.len() == 2 {
            self.square(cluster)?
        } else {
            None
        };
        if let Some((carrier, normal)) = &across {
            starts.push((carrier, [0.5; 2], *normal));
        }
        let mut best: Option<(f64, [usize; 3])> = None;
        for i in 0..starts.len() {
            for j in 0..i {
                for k in 0..j {
                    let volume = dot(starts[i].2, cross(starts[j].2, starts[k].2)).abs();
                    if best.is_none_or(|(v, _)| volume > v) {
                        best = Some((volume, [i, j, k]));
                    }
                }
            }
        }
        let Some((_, three)) = best.filter(|(volume, _)| *volume > SMOOTH * SMOOTH) else {
            return Err(refused(format!(
                "Only {} faces lead to the corner at vertex {cluster}, or they are nearly parallel",
                faces.len()
            )));
        };
        let point = super::section::corner(three.map(|i| (starts[i].0, starts[i].1)))?;
        for ((carrier, near, _), (f, _)) in starts.iter().zip(&faces) {
            let [uv, _] = carrier.foot(point, [0.; 3], *near)?;
            let off = dist(carrier.jet(uv)?[0], point);
            if off > self.tolerance {
                return Err(refused(format!(
                    "Face {f} passes the common corner at vertex {cluster} by {off:.6} mm"
                )));
            }
        }
        Ok(point)
    }

    /// On faces that continue each other, what stands on the edge that stays,
    /// for a vertex on the other side of the gap.
    fn fence(&self, vertex: usize) -> Result<Option<Carrier>> {
        for side in &self.sides {
            let Some(kept) = side.kept else { continue };
            let ends = self.source.edges[side.gap.edges[1 - kept]].vertices;
            let Some(end) = ends.iter().position(|&v| v == vertex) else {
                continue;
            };
            let end = if side.gap.opposite { 1 - end } else { end };
            let edge = &self.source.edges[side.gap.edges[kept]];
            let [at, from] = [end, 1 - end].map(|k| self.source.vertices[edge.vertices[k]].point);
            let Some(run) = edge.curve.evaluate(edge.curve.domain()[end])?.d1 else {
                continue;
            };
            let carrier = self.carrier(side, 1 - kept);
            let [_, du, dv] = carrier.jet(carrier.near(at)?)?;
            let size = dist(at, from).max(self.tolerance);
            let long = |v: V3| mul(v, size / norm(v).max(1e-300));
            let along = long([run[0], run[1], run[2]]);
            return Ok(Some(plane(at, along, long(cross(du, dv)))?));
        }
        Ok(None)
    }

    /// The plane across a free edge that ends at a cluster, and its normal.
    fn square(&self, cluster: usize) -> Result<Option<(Carrier, V3)>> {
        for edge in self.sides.iter().flat_map(|side| side.gap.edges) {
            let record = &self.source.edges[edge];
            let Some(end) = (0..2).find(|&k| self.root[&record.vertices[k]] == cluster) else {
                continue;
            };
            let at = self.source.vertices[record.vertices[end]].point;
            let from = self.source.vertices[record.vertices[1 - end]].point;
            let Some(run) = record.curve.evaluate(record.curve.domain()[end])?.d1 else {
                continue;
            };
            let run = [run[0], run[1], run[2]];
            let run = mul(run, 1. / norm(run).max(1e-300));
            let least = (0..3).fold(0, |m, k| if run[k].abs() < run[m].abs() { k } else { m });
            let mut axis = [0.; 3];
            axis[least] = 1.;
            let u = cross(run, axis);
            let size = dist(at, from).max(self.tolerance);
            let u = mul(u, size / norm(u).max(1e-300));
            return Ok(Some((plane(at, u, cross(run, u))?, run)));
        }
        Ok(None)
    }

    fn close(&self, reach_mm: f64, guard: &mut BudgetGuard) -> std::result::Result<Model, Failure> {
        let source = self.source;
        let corners = self.corners(guard)?;
        let mut places = Places::new();
        for (cluster, vertices) in &self.clusters {
            let point = corners.places[cluster];
            for &v in vertices {
                let moved = dist(source.vertices[v].point, point);
                if moved > reach_mm {
                    let far = format!("Vertex {v} would move by {moved:.6} mm");
                    return Err((self.blame(*cluster), refused(far)));
                }
                places.insert(v, (point, [0.; 2]));
            }
        }
        let mut staged = source.clone();
        let whole = |e| (None, e);
        let mut touched =
            leading_away(source, &mut staged, &corners.shares, &places, guard).map_err(whole)?;
        let mut changed: BTreeSet<usize> = corners.shares.keys().copied().collect();
        for (i, side) in self.sides.iter().enumerate() {
            self.join(side, &places, reach_mm, &mut staged, guard)
                .map_err(|e| (Some(i), e))?;
            changed.extend(side.gap.edges);
            touched.extend(side.uses.map(|u| u[0]));
        }
        for (&v, &(point, _)) in &places {
            staged.vertices[v].point = point;
        }
        for f in touched {
            staged.faces[f].surface = room_for(&staged, f, None, f).map_err(whole)?;
        }
        certify(&staged, &changed, None, self.tolerance, guard).map_err(whole)?;
        Ok(staged)
    }

    /// Author the common curve of one gap and its uses on both faces.
    fn join(
        &self,
        side: &Side,
        places: &Places,
        reach_mm: f64,
        staged: &mut Model,
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let source = self.source;
        let fine = source.tolerance_mm * FIT_SHARE;
        let lead = side.kept.unwrap_or(0);
        let edge = side.gap.edges[lead];
        let other = side.gap.edges[1 - lead];
        let turned = |curve: Curve| -> Result<Curve> {
            if side.gap.opposite {
                curve.reverse()
            } else {
                Ok(curve)
            }
        };
        let vertices = source.edges[edge].vertices;
        let ends = vertices.map(|v| places[&v].0);
        let [_, wire, slot] = side.uses[lead];
        let [_, far_wire, far_slot] = side.uses[1 - lead];
        let carriers = [self.carrier(side, lead), self.carrier(side, 1 - lead)];
        let (curve, across) = if side.kept.is_some() {
            // Its own use was continued together with it.
            let curve = staged.edges[edge].curve.clone();
            let [a, b] = curve.domain();
            let mut stations = Vec::new();
            let mut near = self.uv(side, 1 - lead, Self::across(side.gap, 0.))?;
            for k in 0..=SAMPLES {
                let share = k as f64 / SAMPLES as f64;
                let t = if k == SAMPLES { b } else { a + (b - a) * share };
                let p = curve.evaluate(t)?.point;
                near = carriers[1].foot([p[0], p[1], p[2]], [0.; 3], near)?[0];
                stations.push(Station { t, uv: [near; 2] });
            }
            let section = Section {
                carriers: [carriers[1]; 2],
                old: &curve,
                shift: [[0.; 3]; 2],
                common: [0.; 3],
                stations,
                touches: Vec::new(),
            };
            let across = section.pcurve(&curve, 1, fine, guard)?;
            (curve.clone(), across)
        } else {
            let old = &source.edges[edge].curve;
            let shift = [0, 1].map(|i| sub(ends[i], source.vertices[vertices[i]].point));
            let mut section = Section {
                carriers,
                old,
                shift,
                common: [0.; 3],
                stations: Vec::new(),
                touches: Vec::new(),
            };
            let start = [
                self.uv(side, 0, 0.)?,
                self.uv(side, 1, Self::across(side.gap, 0.))?,
            ];
            section.walk(start, guard)?;
            for (station, end) in [(0, ends[0]), (section.stations.len() - 1, ends[1])] {
                let uv = section.stations[station].uv[0];
                if dist(carriers[0].jet(uv)?[0], end) > self.tolerance {
                    return Err(refused(format!(
                        "The section along edge {edge} does not lead from corner to corner"
                    )));
                }
            }
            let curve = section.curve(ends, fine, guard)?;
            let own = section.pcurve(&curve, 0, fine, guard)?;
            let across = section.pcurve(&curve, 1, fine, guard)?;
            set_use(staged, wire, slot, own)?;
            (curve, across)
        };
        let new = CurveSampler::new(&curve)?;
        for (which, before) in [edge, other].into_iter().enumerate() {
            let before = CurveSampler::new(&source.edges[before].curve)?;
            for k in 0..=SAMPLES {
                let share = k as f64 / SAMPLES as f64;
                let along = if which == 1 {
                    Self::across(side.gap, share)
                } else {
                    share
                };
                let p = new.point_at_fraction3(share)?;
                // Both run nearly alike, so a few neighbours are enough.
                let mut moved = f64::INFINITY;
                for j in -8..=8 {
                    let near = (along + f64::from(j) / 256.).clamp(0., 1.);
                    moved = moved.min(dist(before.point_at_fraction3(near)?, p));
                }
                if moved > 2. * reach_mm {
                    return Err(refused(format!(
                        "The faces meet {moved:.6} mm away from free edge {edge}"
                    )));
                }
            }
        }
        staged.edges[other].curve = turned(curve.clone())?;
        staged.edges[edge].curve = curve;
        set_use(staged, far_wire, far_slot, turned(across)?)
    }
}

#[derive(Default)]
struct Corners {
    places: BTreeMap<usize, V3>,
    /// New ends of the edges that keep their curve, as shares of it.
    shares: BTreeMap<usize, [f64; 2]>,
}
