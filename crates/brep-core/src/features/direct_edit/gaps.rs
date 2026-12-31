//! Close gaps between free edges that are wider than the model tolerance, as
//! they come with imported surfaces. Both faces are continued or trimmed to
//! their common curve, whole corners at once, and ordinary free-edge sewing
//! then joins the edges with its own proofs.
use super::replace::gap::{Gap, meet};
use super::*;
use crate::boolean::trimmed_boolean::shells;
use crate::boolean::trimmed_boolean::through::{Meeting, faces_through_each_other};
use crate::healing::edge_sew::{FreeSewBudget, sew_free_edges_bounded, use_table};
use crate::healing::split_edge;
use nurbs_core::curve::{Curve, CurveSampler};

/// Points at which two edges are compared.
const SAMPLES: usize = 16;
/// A second neighbour this many times further away makes no doubt.
const CLEAR: f64 = 2.;
const MAX_SPLITS: usize = 256;
/// How well the volume has to be known to tell the outside of a shell.
pub(super) const VOLUME_SHARE: f64 = 1e-3;
const VOLUME_CELLS: usize = 200_000;
/// Cells looked at for two faces that may go through each other.
const PAIR_WORK: usize = 2_000;

#[derive(Clone, Copy, Debug)]
pub struct GapBudget {
    /// Widest gap that is closed.
    pub max_gap_mm: f64,
    /// Longest way of a corner to its new place.
    pub max_move_mm: f64,
    pub max_pair_checks: usize,
}

#[derive(Clone, Debug)]
pub struct MetGap {
    /// Edges of the source model, or of its pieces when one had to be split.
    pub edges: [crate::TopoId; 2],
    pub gap_mm: f64,
}

#[derive(Clone, Debug)]
pub struct SkippedGap {
    pub edges: [crate::TopoId; 2],
    pub gap_mm: f64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct GapReport {
    pub model: Model,
    pub met: Vec<MetGap>,
    pub skipped: Vec<SkippedGap>,
    /// Edges divided where a corner of a neighbour lies beside them.
    pub split_edges: usize,
    /// Edges joined, those that already lay on each other included.
    pub sewn_edges: usize,
    pub free_edges: usize,
    /// Longest way of a vertex.
    pub moved_mm: f64,
    /// Why a single closed shell did not become a body.
    pub not_solid: Option<String>,
}

type V3 = [f64; 3];

struct Free {
    edge: usize,
    wire: usize,
    /// Whether the shell passes the edge against its direction.
    against: bool,
    /// It starts and ends at one vertex.
    ring: bool,
    points: Vec<V3>,
    length: f64,
    low: V3,
    high: V3,
}

struct Search {
    left: usize,
}

impl Search {
    fn spend(&mut self) -> Result<()> {
        self.left = self.left.checked_sub(1).ok_or_else(|| {
            error(
                "BREP_RESOURCE_LIMIT",
                "The search for gaps used up its pair checks",
            )
        })?;
        Ok(())
    }
}

fn free(model: &Model) -> Result<Vec<Free>> {
    let mut all = with_rings(model)?;
    all.retain(|edge| !edge.ring);
    Ok(all)
}

fn with_rings(model: &Model) -> Result<Vec<Free>> {
    let table = use_table(model)?;
    let mut all = Vec::new();
    for (i, edge) in model.edges.iter().enumerate() {
        let [only] = &table[i][..] else { continue };
        let ring = edge.vertices[0] == edge.vertices[1];
        if edge.degenerate || (edge.curve.periodic && !ring) {
            continue;
        }
        let sampler = CurveSampler::new(&edge.curve)?;
        let points: Vec<V3> = (0..=SAMPLES)
            .map(|k| sampler.point_at_fraction3(k as f64 / SAMPLES as f64))
            .collect::<nurbs_core::Result<_>>()?;
        let bound = |pick: fn(f64, f64) -> f64| {
            let first = points[0];
            points
                .iter()
                .fold(first, |m, p| [0, 1, 2].map(|i| pick(m[i], p[i])))
        };
        let reversed = model.loops[only.wire].coedges[only.slot].reversed;
        all.push(Free {
            edge: i,
            wire: only.wire,
            ring,
            against: reversed ^ only.face_reversed,
            length: points.windows(2).map(|w| dist(w[0], w[1])).sum(),
            low: bound(f64::min),
            high: bound(f64::max),
            points,
        });
    }
    Ok(all)
}

/// The nearest point of the curve: its distance and parameter.
pub(crate) fn nearest(model: &Model, edge: usize, p: V3) -> Result<(f64, f64)> {
    let curve = &model.edges[edge].curve;
    let options = nurbs_core::point_inversion::PointInversionOptions::default();
    let on = |curve: &Curve| -> Result<(f64, f64)> {
        let found = nurbs_core::point_inversion::invert_point(curve, &p, options)?;
        Ok((found.criteria.distance, found.parameter))
    };
    // Arcs of a circle meet at a full knot, where the curve has no derivative
    // of its own: each piece between such knots is searched by itself.
    let mut ends = curve.domain().to_vec();
    for run in curve.knots.chunk_by(|a, b| a == b) {
        if run.len() >= curve.degree && ends[0] < run[0] && run[0] < ends[1] {
            ends.push(run[0]);
        }
    }
    if ends.len() == 2 {
        return on(curve);
    }
    ends.sort_by(f64::total_cmp);
    let mut best = (f64::INFINITY, ends[0]);
    for piece in ends.windows(2) {
        let found = on(&curve.trim(piece[0], piece[1])?)?;
        if found.0 < best.0 {
            best = found;
        }
    }
    Ok(best)
}

fn apart(a: &Free, b: &Free, by: f64) -> bool {
    (0..3).any(|k| a.low[k] - by > b.high[k] || b.low[k] - by > a.high[k])
}

/// The width of the gap if both edges run beside each other from end to end.
fn width(model: &Model, a: &Free, b: &Free, limit: f64) -> Result<Option<f64>> {
    wide(model, [a, b], a.against == b.against, limit)
}

fn wide(model: &Model, [a, b]: [&Free; 2], opposite: bool, limit: f64) -> Result<Option<f64>> {
    let across = |k: usize| if opposite { SAMPLES - k } else { k };
    let mut widest = 0f64;
    for k in [0, SAMPLES] {
        widest = widest.max(dist(a.points[k], b.points[across(k)]));
    }
    if widest > limit {
        return Ok(None);
    }
    for &point in &a.points[1..SAMPLES] {
        widest = widest.max(nearest(model, b.edge, point)?.0);
        if widest > limit {
            return Ok(None);
        }
    }
    Ok(Some(widest))
}

/// Why a surface stays open where two free edges lie together, but their faces look
/// to different sides.
fn contrary(model: &Model, limit: f64, search: &mut Search) -> Result<Option<String>> {
    let edges = free(model)?;
    for (i, a) in edges.iter().enumerate() {
        for b in &edges[i + 1..] {
            if a.wire == b.wire || apart(a, b, limit) {
                continue;
            }
            search.spend()?;
            if a.length.min(b.length) > CLEAR * limit
                && wide(model, [a, b], a.against != b.against, limit)?.is_some()
            {
                let reason = "Two neighbouring faces look to opposite sides; turn one of them over";
                return Ok(Some(reason.into()));
            }
        }
    }
    Ok(None)
}

/// The same edge with curves that end where they start instead of going round.
fn unrolled(model: &Model, edge: usize) -> Result<Model> {
    let mut copy = model.clone();
    let plain = &mut *copy;
    let own = std::iter::once(&mut plain.edges[edge].curve);
    let uses = plain.loops.iter_mut().flat_map(|wire| &mut wire.coedges);
    let uses = uses.filter(|c| c.edge == edge).map(|c| &mut c.pcurve);
    for curve in own.chain(uses).filter(|curve| curve.periodic) {
        let [a, b] = curve.domain();
        *curve = curve.trim(a, b)?;
    }
    copy.validate()?;
    Ok(copy)
}

/// Divide the first closed edge that runs beside others all around, so that its
/// arcs are treated as any other edge. A corner of a neighbour is the better place.
fn open_ring(model: &Model, limit: f64, search: &mut Search) -> Result<Option<Model>> {
    let edges = with_rings(model)?;
    for ring in edges.iter().filter(|edge| edge.ring) {
        let mut beside = [false; SAMPLES];
        let mut corner = (CLEAR * limit.max(ring.length / 32.), None);
        for other in &edges {
            if other.wire == ring.wire || apart(ring, other, limit) {
                continue;
            }
            search.spend()?;
            for (near, &p) in beside.iter_mut().zip(&ring.points) {
                *near = *near || nearest(model, other.edge, p)?.0 <= limit;
            }
            for p in [other.points[0], other.points[SAMPLES]] {
                let way = dist(ring.points[0], p);
                let (far, t) = nearest(model, ring.edge, p)?;
                if far <= limit && way > corner.0 {
                    corner = (way, Some(t));
                }
            }
        }
        if beside.contains(&false) {
            continue;
        }
        let [a, b] = model.edges[ring.edge].curve.domain();
        let t = corner.1.unwrap_or(f64::midpoint(a, b));
        return Ok(Some(
            split_edge(&unrolled(model, ring.edge)?, ring.edge, t)?.0,
        ));
    }
    Ok(None)
}

/// Divide the first edge beside whose middle a neighbour ends.
fn divide(model: &Model, limit: f64, search: &mut Search) -> Result<Option<Model>> {
    let edges = free(model)?;
    for long in &edges {
        for other in &edges {
            if other.wire == long.wire || apart(long, other, limit) {
                continue;
            }
            search.spend()?;
            for end in [0, SAMPLES] {
                let p = other.points[end];
                let ends = [long.points[0], long.points[SAMPLES]];
                if ends.iter().any(|&q| dist(p, q) <= CLEAR * limit) {
                    continue;
                }
                let (far, t) = nearest(model, long.edge, p)?;
                // The neighbour has to run along, not to lead away.
                let next = other.points[if end == 0 { 1 } else { SAMPLES - 1 }];
                if far > limit || nearest(model, long.edge, next)?.0 > limit {
                    continue;
                }
                return Ok(Some(split_edge(model, long.edge, t)?.0));
            }
        }
    }
    Ok(None)
}

struct Pair {
    gap: Gap,
    width: f64,
}

/// Pairs of edges that belong together, and those in doubt with the reason.
type Pairs = (Vec<Pair>, Vec<(Pair, String)>);

/// Whether two edges of one face lie at far ends of it, as those of a rolled
/// face beside its seam do. The sides of a narrow notch lie side by side.
fn rolled(model: &Model, a: &Free, b: &Free, limit: f64) -> Result<bool> {
    let mut at = Vec::new();
    for edge in [a, b] {
        let wire = &model.loops[edge.wire].coedges;
        let Some(coedge) = wire.iter().find(|c| c.edge == edge.edge) else {
            return Ok(false);
        };
        at.push(model.coedge_uv_sampler(coedge)?(0.5)?);
    }
    let face = model.faces.iter().find(|f| f.outer == a.wire);
    let Some(face) = face.filter(|_| a.against == b.against) else {
        return Ok(false);
    };
    // Along the face from one edge to the other, in short steps.
    let mut way = 0.;
    let mut last: Option<V3> = None;
    for k in 0..=SAMPLES {
        let share = k as f64 / SAMPLES as f64;
        let [u, v] = [0, 1].map(|i| at[0][i] + (at[1][i] - at[0][i]) * share);
        let p = face.surface.evaluate(u, v)?.point;
        way += last.map_or(0., |q| dist(q, p));
        last = Some(p);
    }
    Ok(way > SAMPLES as f64 * limit)
}

/// Pairs between different boundaries, or between the two ends of rolled faces.
fn pairs(model: &Model, limit: f64, seams: bool, search: &mut Search) -> Result<Pairs> {
    let edges = free(model)?;
    let mut found: Vec<([usize; 2], f64)> = Vec::new();
    for (i, a) in edges.iter().enumerate() {
        for (j, b) in edges.iter().enumerate().skip(i + 1) {
            if (a.wire == b.wire) != seams || apart(a, b, limit) {
                continue;
            }
            search.spend()?;
            if seams && !rolled(model, a, b, limit)? {
                continue;
            }
            if a.length.min(b.length) <= CLEAR * limit {
                continue;
            }
            if let Some(wide) = width(model, a, b, limit)? {
                found.push(([i, j], wide));
            }
        }
    }
    let mut good = Vec::new();
    let mut doubtful = Vec::new();
    for &([i, j], wide) in &found {
        // Another neighbour of either edge that is about as near.
        let rival = found
            .iter()
            .filter(|(pair, _)| *pair != [i, j] && (pair.contains(&i) || pair.contains(&j)))
            .map(|(_, w)| *w)
            .fold(f64::INFINITY, f64::min);
        let gap = Gap {
            edges: [edges[i].edge, edges[j].edge],
            opposite: edges[i].against == edges[j].against,
        };
        let pair = Pair { gap, width: wide };
        if rival >= CLEAR * wide.max(model.tolerance_mm) {
            good.push(pair);
        } else if wide < CLEAR * rival {
            let reason = format!("Another free edge is {rival:.6} mm away, about as near");
            doubtful.push((pair, reason));
        }
    }
    Ok((good, doubtful))
}

/// Gives closed shells their bodies, unless their faces go through each other.
fn sound(model: Model) -> Result<(Model, Option<String>)> {
    let (solid, refusal) = solidify(model.clone(), VOLUME_CELLS)?;
    if solid.bodies.len() == model.bodies.len() {
        return Ok((solid, refusal));
    }
    // A pair that cannot be decided does not hold the body back.
    let Ok(report) = faces_through_each_other(&solid, PAIR_WORK) else {
        return Ok((solid, refusal));
    };
    let Some(at) = report.found.first() else {
        return Ok((solid, refusal));
    };
    let how = match at.how {
        Meeting::Through => "go through",
        Meeting::Lying => "lie on",
    };
    let [x, y, z] = at.point;
    let [a, b] = at.faces.map(|f| f + 1);
    let reason = format!("Faces {a} and {b} {how} each other at [{x:.3}, {y:.3}, {z:.3}]");
    Ok((model, Some(reason)))
}

/// Give the only shell of a model its body once it is closed. The shell may
/// look inwards as a whole; the ordinary audit of a solid decides.
pub(super) fn solidify(model: Model, cells: usize) -> Result<(Model, Option<String>)> {
    if !model.bodies.is_empty() || model.shells.len() != 1 || !model.shells[0].closed {
        return several(model);
    }
    let mut refusal = String::new();
    for turned in [false, true] {
        let mut solid = model.clone();
        if turned {
            for face in &mut solid.shells[0].faces {
                face.reversed = !face.reversed;
            }
        }
        solid.bodies.push(brep_topology::Body {
            outer_shell: 0,
            inner_shells: Vec::new(),
        });
        solid.inherit_topology_ids(&[&model]);
        solid.validate()?;
        // The audit does not say which way the shell looks.
        let material = crate::solid_audit::audit_solid(&solid).and_then(|_| {
            if let Ok(outward) = shells::encloses(&solid, 0) {
                return if outward {
                    Ok(())
                } else {
                    Err(unsupported("The surface looks inwards"))
                };
            }
            crate::analysis::mass_properties(&solid, VOLUME_SHARE, cells).map(|_| ())
        });
        match material {
            Ok(()) => return Ok((solid, None)),
            Err(e) if !turned => refusal = e.message,
            Err(_) => {}
        }
    }
    Ok((model, Some(refusal)))
}

/// Bodies of closed shells that have none yet, when there is more than one shell.
fn several(model: Model) -> Result<(Model, Option<String>)> {
    let owned: BTreeSet<usize> = (model.bodies.iter())
        .flat_map(|b| std::iter::once(b.outer_shell).chain(b.inner_shells.iter().copied()))
        .collect();
    let loose: Vec<usize> = (0..model.shells.len())
        .filter(|s| model.shells[*s].closed && !owned.contains(s))
        .collect();
    if loose.is_empty() {
        return Ok((model, None));
    }
    let made = |model: &Model| {
        let bodies = shells::bodies(model, &loose)?;
        let mut solid = model.clone();
        solid.bodies.extend(bodies);
        solid.inherit_topology_ids(&[model]);
        solid.validate()?;
        if solid.shells.iter().all(|s| s.closed) {
            crate::solid_audit::audit_solid(&solid)?;
        }
        Ok(solid)
    };
    let error: Error = match made(&model) {
        Ok(solid) => return Ok((solid, None)),
        Err(e) => e,
    };
    // Shells of their own that look inwards are turned; of two nested ones one is a cavity.
    let mut turned = model.clone();
    for &s in &loose {
        if matches!(shells::encloses(&model, s), Ok(false)) {
            for face in &mut turned.shells[s].faces {
                face.reversed = !face.reversed;
            }
        }
    }
    Ok(match made(&turned) {
        Ok(solid) => (solid, None),
        Err(_) => (model, Some(error.message)),
    })
}

fn sew(
    model: &Model,
    max_pair_checks: usize,
    known: Option<(usize, &[usize])>,
) -> Result<(Model, crate::healing::edge_sew::FreeSewReport)> {
    let limits = FreeSewBudget {
        user_cap_mm: model.tolerance_mm,
        cumulative_cap_mm: f64::MAX,
        max_candidates: 4096,
        max_pair_checks: max_pair_checks.clamp(1, 10_000_000),
        require_closed: false,
    };
    sew_free_edges_bounded(model, limits, known)
}

struct Closing {
    model: Model,
    met: Vec<MetGap>,
    skipped: Vec<SkippedGap>,
    sewn_edges: usize,
    moved_mm: f64,
    limits: GapBudget,
}

impl Closing {
    /// Bring the edges of all pairs together and join them. A pair whose faces do
    /// not meet is reported and the others go on without it.
    fn close(&mut self, (mut open, doubtful): Pairs, guard: &mut BudgetGuard) -> Result<()> {
        let named = |model: &Model, gap: Gap| gap.edges.map(|e| model.1.edges[e]);
        let skip = |model: &Model, pair: &Pair, reason: String| SkippedGap {
            edges: named(model, pair.gap),
            gap_mm: pair.width,
            reason,
        };
        for (pair, reason) in doubtful {
            self.skipped.push(skip(&self.model, &pair, reason));
        }
        let staged = loop {
            if open.is_empty() {
                return Ok(());
            }
            let gaps: Vec<Gap> = open.iter().map(|p| p.gap).collect();
            match meet(&self.model, &gaps, self.limits.max_move_mm, guard) {
                Ok(staged) => break staged,
                Err((Some(i), e)) if e.code != "BREP_RESOURCE_LIMIT" => {
                    let pair = open.remove(i);
                    self.skipped.push(skip(&self.model, &pair, e.message));
                }
                Err((_, e)) => return Err(e),
            }
        };
        self.met.extend(open.iter().map(|p| MetGap {
            edges: named(&self.model, p.gap),
            gap_mm: p.width,
        }));
        for (old, new) in self.model.vertices.iter().zip(&staged.vertices) {
            self.moved_mm = self.moved_mm.max(dist(old.point, new.point));
        }
        staged.validate()?;
        // Two arcs of a ring share both ends, so each pair is named to the sewing.
        let known: Vec<_> = open.iter().map(|p| named(&staged, p.gap)).collect();
        self.model = staged;
        for [stays, joins] in known {
            let find = |id| self.model.1.edges.iter().position(|e| *e == id);
            let (Some(stays), Some(joins)) = (find(stays), find(joins)) else {
                return Err(error(SUPPRESS_UNSUPPORTED, "An edge of a gap was lost"));
            };
            let known = Some((joins, &[stays][..]));
            let joined = sew(&self.model, self.limits.max_pair_checks, known);
            let (next, _) = joined.map_err(|e| {
                let reason = format!(
                    "The edges of a gap were brought together but not joined: {}",
                    e.message
                );
                error(SUPPRESS_UNSUPPORTED, reason)
            })?;
            self.model = next;
            self.sewn_edges += 1;
        }
        Ok(())
    }
}

/// Close every gap up to the given width. A gap whose faces do not meet nearby
/// stays open and is reported with the reason.
pub fn close_gaps(source: &Model, limits: GapBudget, budget: &Budget) -> Result<GapReport> {
    let GapBudget {
        max_gap_mm,
        max_move_mm,
        max_pair_checks,
    } = limits;
    let positive = |x: f64| x.is_finite() && x > 0.;
    if !positive(max_gap_mm) || !positive(max_move_mm) || max_move_mm < max_gap_mm {
        let message = "The gap must be positive and not wider than the allowed movement";
        return Err(error(SUPPRESS_INVALID, message));
    }
    source.validate()?;
    let mut guard = budget.guard("close-gaps");
    let mut search = Search {
        left: max_pair_checks,
    };
    // What already lies together is joined first and keeps its geometry.
    let (model, first) = sew(source, max_pair_checks, None)?;
    let mut work = Closing {
        model,
        met: Vec::new(),
        skipped: Vec::new(),
        sewn_edges: first.records.len(),
        moved_mm: 0.,
        limits,
    };
    // A face rolled up to its own seam comes next: its ends become rings then.
    let seams = pairs(&work.model, max_gap_mm, true, &mut search)?;
    work.close(seams, &mut guard)?;
    let mut split_edges = 0;
    loop {
        let ring = open_ring(&work.model, max_gap_mm, &mut search)?;
        let Some(next) = ring.map_or_else(
            || divide(&work.model, max_gap_mm, &mut search),
            |m| Ok(Some(m)),
        )?
        else {
            break;
        };
        guard.tick()?;
        split_edges += 1;
        if split_edges > MAX_SPLITS {
            return Err(error(
                "BREP_RESOURCE_LIMIT",
                "Too many edges need a division",
            ));
        }
        work.model = next;
    }
    let between = pairs(&work.model, max_gap_mm, false, &mut search)?;
    work.close(between, &mut guard)?;
    let Closing {
        model,
        met,
        skipped,
        sewn_edges,
        moved_mm,
        ..
    } = work;
    let (model, mut not_solid) = sound(model)?;
    if not_solid.is_none() && model.bodies.is_empty() {
        not_solid = contrary(&model, max_gap_mm, &mut search)?;
    }
    Ok(GapReport {
        free_edges: with_rings(&model)?.len(),
        model,
        met,
        skipped,
        split_edges,
        sewn_edges,
        moved_mm,
        not_solid,
    })
}
