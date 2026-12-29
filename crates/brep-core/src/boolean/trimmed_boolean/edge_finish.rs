//! Round or bevel edges of any body whose faces are planes, cylinders, cones, spheres or
//! tori beside a straight edge or beside an arc around their common axis.
//!
//! The material between the edge and the new face is built as a body of its own and is
//! cut away, or added in an inner corner, by the general Boolean. So the rest of the body
//! may have any shape. An edge is finished together with every edge that goes on smoothly.
//! A ball rounds the corner of three planes whose edges are all rounded; in other corners
//! the new faces cut each other. Where outer and inner edges meet, one is finished first
//! and the others then go around the corner along its new face.
use super::symmetry::{Flat, Frame, frame};
use super::*;
use crate::operations::boolean_by_faces;
use crate::transform::affine;
use crate::{ChangeSet, prism};
use nurbs_core::analysis::analytic_recognition::{AnalyticPrimitive, recognize_analytic_surface};
use nurbs_core::numerics::progress::is_cancelled;

mod ball;
mod bodies;
mod build;
mod ends;
mod finish;
mod inside;
mod section;
mod stages;
mod strip;
mod taper;
pub use finish::Finish;
use section::{Corner, Cut, around, outline, rectangle, sector};

/// Edges on one line or one circle that got one new face.
#[derive(Clone, Debug)]
pub struct FinishedRun {
    /// Edges of the given body, also those that were not chosen but go on smoothly once
    /// others are finished. None for a new edge around a corner.
    pub edges: Vec<usize>,
    /// Material was added in an inner corner.
    pub inner: bool,
    /// The run goes round a whole circle.
    pub closed: bool,
}

#[derive(Clone, Debug)]
pub struct FinishedEdges {
    pub model: Model,
    pub runs: Vec<FinishedRun>,
}

/// Directions closer than this are one.
const SMOOTH: f64 = 1e-4;
const REFUSED: &str = "BREP_EDGE_FINISH_REFUSED";

fn refused(message: impl Into<String>) -> Error {
    Error::new(REFUSED, message)
}

fn too_far() -> Error {
    refused(
        "The size runs past a face beside the edge or into an opening in it; choose a smaller one",
    )
}

/// An edge as a stretch of a line or an arc, counterclockwise around its axis.
struct Span {
    edge: usize,
    /// Point on the axis: of a line, its first end.
    origin: V3,
    axis: V3,
    /// None for a line.
    radius: Option<f64>,
    /// Length of a line or angle of an arc.
    extent: f64,
    /// Vertices at its start and end along the axis or around it.
    tips: [usize; 2],
}

/// One of the two faces beside an edge at some point of it.
struct Beside {
    face: usize,
    outward: V3,
    /// Along the face, away from the edge.
    into: V3,
}

fn span(model: &Model, edge: usize) -> Result<Span> {
    let record = &model.edges[edge];
    let near = 4. * model.tolerance_mm;
    let [a, b] = record.curve.domain();
    const N: usize = 16;
    let points = (0..=N)
        .map(|k| piece_of(&record.curve, a + (b - a) * k as f64 / N as f64))
        .collect::<Result<Vec<V3>>>()?;
    let (from, to) = (points[0], points[N]);
    let other = || refused("The edge is neither straight nor a part of a circle");
    if let Some(axis) = unit(sub(to, from)).filter(|_| dist(from, to) > near) {
        let straight = |p: &V3| {
            let v = sub(*p, from);
            norm(sub(v, scale(axis, dot(v, axis)))) <= near
        };
        if points.iter().all(straight) {
            return Ok(Span {
                edge,
                origin: from,
                axis,
                radius: None,
                extent: dist(from, to),
                tips: record.vertices,
            });
        }
    }
    // The first eighth of a circle at most: three of its points in their order.
    let (p, q, r) = (points[0], points[N / 8], points[N / 4]);
    let (x, y) = (sub(q, p), sub(r, p));
    let normal = cross(x, y);
    let square = dot(normal, normal);
    let axis = unit(normal).filter(|_| square > 0.).ok_or_else(other)?;
    let part = add(
        scale(cross(normal, x), dot(y, y)),
        scale(cross(y, normal), dot(x, x)),
    );
    let origin = add(p, scale(part, 0.5 / square));
    let radius = dist(p, origin);
    let round = |p: &V3| {
        let v = sub(*p, origin);
        dot(v, axis).abs() <= near && (norm(v) - radius).abs() <= near
    };
    if !points.iter().all(round) {
        return Err(other());
    }
    let extent = (points.windows(2))
        .map(|w| {
            let (u, v) = (sub(w[0], origin), sub(w[1], origin));
            dot(axis, cross(u, v)).atan2(dot(u, v))
        })
        .sum();
    Ok(Span {
        edge,
        origin,
        axis,
        radius: Some(radius),
        extent,
        tips: record.vertices,
    })
}

impl Span {
    /// Whether another span continues the same line or circle.
    fn goes_on(&self, other: &Self, near: f64) -> bool {
        let size = self.radius.unwrap_or(self.extent.max(other.extent));
        if norm(cross(self.axis, other.axis)) * size > near {
            return false;
        }
        match (self.radius, other.radius) {
            (Some(r), Some(s)) => (r - s).abs() <= near && dist(self.origin, other.origin) <= near,
            (None, None) => {
                let v = sub(other.origin, self.origin);
                norm(sub(v, scale(self.axis, dot(v, self.axis)))) <= near
            }
            _ => false,
        }
    }

    /// The same with another direction of the axis.
    fn along(mut self, axis: V3) -> Self {
        if dot(self.axis, axis) < 0. {
            self.axis = scale(self.axis, -1.);
            self.tips.reverse();
        }
        self
    }
}

/// The faces beside an edge at the share `s` of its length.
fn beside(model: &Model, edge: usize, s: f64) -> Result<[Beside; 2]> {
    let curve = &model.edges[edge].curve;
    let [a, b] = curve.domain();
    let t = a + (b - a) * s;
    let mut out = Vec::new();
    for (face, record) in model.faces.iter().enumerate() {
        for wire in std::iter::once(&record.outer).chain(&record.holes) {
            for c in model.loops[*wire].coedges.iter().filter(|c| c.edge == edge) {
                let (uv, _) = on_use(model, c, t)?;
                let normal = (record.surface.evaluate(uv[0], uv[1])?)
                    .unit_normal()
                    .ok_or_else(|| refused("A face has no normal on its edge"))?;
                let d = super::contacts::heading(curve, t)?;
                let d = if c.reversed { scale(d, -1.) } else { d };
                // The material of a face lies on the left of its boundary.
                let into = cross(normal, d);
                let outward = if face_reversed(model, face) {
                    scale(normal, -1.)
                } else {
                    normal
                };
                out.push(Beside {
                    face,
                    outward,
                    into,
                });
            }
        }
    }
    out.try_into()
        .map_err(|_| refused("The edge does not join two faces"))
}

/// Edges at a vertex that go on smoothly between faces that go on smoothly.
fn next(model: &Model, edge: usize, vertex: usize) -> Result<Option<usize>> {
    let end = |e: usize| -> f64 { f64::from(u8::from(model.edges[e].vertices[0] != vertex)) };
    let leaving = |e: usize, s: f64| -> Result<V3> {
        let curve = &model.edges[e].curve;
        let [a, b] = curve.domain();
        let d = super::contacts::heading(curve, a + (b - a) * s)?;
        Ok(if s > 0.5 { scale(d, -1.) } else { d })
    };
    let own = beside(model, edge, end(edge))?;
    let back = leaving(edge, end(edge))?;
    for (e, record) in model.edges.iter().enumerate() {
        if e == edge || record.degenerate || !record.vertices.contains(&vertex) {
            continue;
        }
        if dot(leaving(e, end(e))?, back) > SMOOTH.mul_add(SMOOTH, -1.) {
            continue;
        }
        let Ok(theirs) = beside(model, e, end(e)) else {
            continue;
        };
        let like = |a: &Beside, b: &Beside| norm(sub(a.outward, b.outward)) <= SMOOTH;
        if (like(&own[0], &theirs[0]) && like(&own[1], &theirs[1]))
            || (like(&own[0], &theirs[1]) && like(&own[1], &theirs[0]))
        {
            return Ok(Some(e));
        }
    }
    Ok(None)
}

/// The figure of a face, planes included.
fn figure(model: &Model, site: &Site, face: usize) -> Result<AnalyticPrimitive> {
    if site.carrier.is_plane() {
        let (p, normal) = super::nodes::plane_at(site)?;
        return Ok(AnalyticPrimitive::Plane {
            normal,
            offset: -dot(normal, p),
        });
    }
    let surface = &model.faces[face].surface;
    recognize_analytic_surface(surface, 4. * model.tolerance_mm)
        .unwrap_or(None)
        .map(|r| r.primitive)
        .ok_or_else(|| {
            refused("A face beside the edge is not a plane, cylinder, cone, sphere or torus")
        })
}

/// Edges on one line or circle with everything needed to build their tool.
struct Run {
    edges: Vec<usize>,
    frame: Frame,
    corner: Corner,
    /// From the start: length of a line or angle of an arc.
    extent: f64,
    closed: bool,
    /// Direction from the axis to the start of an arc.
    start: V3,
    tips: [usize; 2],
    faces: BTreeSet<usize>,
    /// Size of the section at the start and at the end where it changes along the run.
    sizes: Option<[f64; 2]>,
    /// The one radius of a run beside an edge whose radius changes.
    even: Option<f64>,
}

struct Tool<'m> {
    model: &'m Model,
    sites: Vec<std::cell::OnceCell<Site>>,
    near: f64,
}

impl<'m> Tool<'m> {
    fn site(&self, face: usize) -> Result<&Site> {
        if self.sites[face].get().is_none() {
            let site = Site::new(self.model, face)?;
            let _ = self.sites[face].set(site);
        }
        (self.sites[face].get()).ok_or_else(|| refused("A face could not be prepared"))
    }

    /// The axis of a span. That of an arc comes from the faces beside it where they know it:
    /// an edge that was followed point by point is less exact than its faces.
    fn settled(&self, span: &Span, sides: &[Beside; 2]) -> Result<(V3, V3)> {
        let (mut origin, mut axis) = (span.origin, span.axis);
        let Some(radius) = span.radius else {
            return Ok((origin, axis));
        };
        let mut known = Vec::new();
        for side in sides {
            if let Ok(figure) = figure(self.model, self.site(side.face)?, side.face) {
                known.push(figure);
            }
        }
        // A plane first: its normal is the most exact direction.
        known.sort_by_key(|f| !matches!(f, AnalyticPrimitive::Plane { .. }));
        let along = |f: &AnalyticPrimitive| match *f {
            AnalyticPrimitive::Plane { normal, .. } => Some(normal),
            AnalyticPrimitive::Cylinder { axis, .. }
            | AnalyticPrimitive::Cone { axis, .. }
            | AnalyticPrimitive::Torus { axis, .. } => Some(axis),
            AnalyticPrimitive::Sphere { .. } => None,
        };
        let same = |a: &V3| norm(cross(*a, span.axis)) * radius <= self.near;
        if let Some(found) = known.iter().filter_map(along).find(same) {
            axis = scale(found, dot(found, axis).signum());
        }
        let on = |f: &AnalyticPrimitive| match *f {
            AnalyticPrimitive::Plane { .. } => None,
            AnalyticPrimitive::Cylinder { point: p, .. }
            | AnalyticPrimitive::Cone { apex: p, .. }
            | AnalyticPrimitive::Torus { center: p, .. }
            | AnalyticPrimitive::Sphere { center: p, .. } => {
                Some(add(p, scale(axis, dot(axis, sub(origin, p)))))
            }
        };
        let near = |p: &V3| dist(*p, span.origin) <= self.near;
        if let Some(found) = known.iter().filter_map(on).find(near) {
            origin = found;
        }
        Ok((origin, axis))
    }

    fn run(&self, spans: Vec<Span>) -> Result<Run> {
        let model = self.model;
        let first = &spans[0];
        let sides = beside(model, first.edge, 0.5)?;
        let (origin, axis) = self.settled(first, &sides)?;
        let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
        for s in &spans {
            for v in s.tips {
                *uses.entry(v).or_default() += 1;
            }
        }
        let open: Vec<usize> = (uses.iter()).filter(|x| *x.1 == 1).map(|x| *x.0).collect();
        let closed = open.is_empty();
        let extent: f64 = spans.iter().map(|s| s.extent).sum();
        if closed && first.radius.is_none() {
            return Err(refused("The edges on one line overlap"));
        }
        let lead = (spans.iter())
            .find(|s| closed || open.contains(&s.tips[0]))
            .ok_or_else(|| refused("The edges on one line do not follow each other"))?;
        let last = (spans.iter())
            .find(|s| closed || open.contains(&s.tips[1]))
            .ok_or_else(|| refused("The edges on one line do not follow each other"))?;
        let begin = model.vertices[lead.tips[0]].point;
        let frame = match first.radius {
            Some(_) => frame(origin, axis, true),
            None => frame(begin, axis, false),
        }
        .ok_or_else(|| refused("The edge has no direction"))?;
        let start = match first.radius {
            Some(_) => unit(sub(begin, origin)).unwrap_or(frame.across[0]),
            None => frame.across[0],
        };
        if dot(sides[0].into, sides[1].outward).abs() <= 1e-3 {
            return Err(refused("The faces are already smooth at the edge"));
        }
        let curve = &model.edges[first.edge].curve;
        let [a, b] = curve.domain();
        let p = piece_of(curve, a.midpoint(b))?;
        let radial = unit(sub(p, origin)).unwrap_or(start);
        let flat = |v: V3| -> Uv {
            if frame.turned {
                [dot(v, radial), dot(v, frame.axis)]
            } else {
                frame.across.map(|x| dot(v, x))
            }
        };
        let at = flat(sub(p, frame.origin));
        let size = self
            .site(sides[0].face)?
            .size()
            .max(self.site(sides[1].face)?.size());
        let mut walls = Vec::new();
        for side in &sides {
            let figure = figure(model, self.site(side.face)?, side.face)?;
            let profile = frame.profile(&figure, size, self.near).ok_or_else(|| {
                refused(if frame.turned {
                    "A face beside the edge does not turn around the axis of the edge"
                } else {
                    "A face beside the edge does not run along the edge"
                })
            })?;
            let (n, t) = (flat(side.outward), flat(side.into));
            walls.push(
                Flat::wall(&profile, at, n, t, self.near)
                    .ok_or_else(|| refused("A face beside the edge does not reach it"))?,
            );
        }
        let [Some(one), Some(two)] = [walls.first().copied(), walls.get(1).copied()] else {
            return Err(refused("The edge does not join two faces"));
        };
        let corner = Corner::new(at, [one, two])
            .ok_or_else(|| refused("The faces are already smooth at the edge"))?;
        let mut faces = BTreeSet::new();
        for s in &spans {
            let both = beside(model, s.edge, 0.5)?;
            faces.extend(both.map(|b| b.face));
        }
        Ok(Run {
            edges: spans.iter().map(|s| s.edge).collect(),
            corner,
            extent,
            closed,
            start,
            tips: [lead.tips[0], last.tips[1]],
            faces,
            frame,
            sizes: None,
            even: None,
        })
    }

    /// Outward normals of the faces that end a run at a vertex, besides its own.
    fn ending(&self, run: &Run, vertex: usize) -> Result<Vec<(usize, V3)>> {
        let model = self.model;
        let mut all: Vec<(usize, V3)> = Vec::new();
        let mut own = Vec::new();
        for (e, record) in model.edges.iter().enumerate() {
            if record.degenerate || !record.vertices.contains(&vertex) {
                continue;
            }
            let end = f64::from(u8::from(record.vertices[0] != vertex));
            for b in beside(model, e, end)? {
                if run.faces.contains(&b.face) {
                    own.push(b.outward);
                } else {
                    all.push((b.face, b.outward));
                }
            }
        }
        let mut out: Vec<(usize, V3)> = Vec::new();
        for (f, n) in all {
            let known = |m: &V3| norm(sub(*m, n)) <= SMOOTH;
            // Another face of the same wall goes on beyond the end.
            if !own.iter().any(known) && !out.iter().any(|x| known(&x.1)) {
                out.push((f, n));
            }
        }
        Ok(out)
    }

    /// The matrix from the coordinates of a tool to those of the body.
    fn place(run: &Run) -> [[f64; 4]; 4] {
        let f = &run.frame;
        let columns = if f.turned {
            [run.start, cross(f.axis, run.start), f.axis, f.origin]
        } else {
            [f.across[0], f.across[1], f.axis, f.origin]
        };
        std::array::from_fn(|i| {
            if i == 3 {
                [0., 0., 0., 1.]
            } else {
                std::array::from_fn(|k| columns[k][i])
            }
        })
    }

    /// The point of the body over a point of the section at a place along the run.
    fn over(run: &Run, at: Uv, s: f64) -> V3 {
        let f = &run.frame;
        let at = run.sized(at, run.size_at(s));
        if f.turned {
            let (sin, cos) = s.sin_cos();
            let out = add(scale(run.start, cos), scale(cross(f.axis, run.start), sin));
            return add(f.origin, add(scale(out, at[0]), scale(f.axis, at[1])));
        }
        let foot = add(scale(f.across[0], at[0]), scale(f.across[1], at[1]));
        add(f.origin, add(foot, scale(f.axis, s)))
    }
}

/// Runs of the chosen edges and of all that go on smoothly from them, with the vertices
/// where they do.
fn collect(
    tool: &Tool,
    edges: impl IntoIterator<Item = usize>,
    alone: Option<usize>,
) -> Result<(Vec<Run>, BTreeSet<usize>)> {
    let (model, near) = (tool.model, tool.near);
    let mut chosen = BTreeSet::new();
    let mut links: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    let mut open: Vec<usize> = edges.into_iter().collect();
    while let Some(e) = open.pop() {
        if model.edges.get(e).is_none_or(|e| e.degenerate) {
            return Err(refused("Choose an edge of the body"));
        }
        if !chosen.insert(e) {
            continue;
        }
        let ends = model.edges[e].vertices;
        for v in ends {
            // A circle of one edge follows itself.
            if ends[0] != ends[1]
                && let Some(f) = next(model, e, v)?
            {
                links.entry(v).or_default().extend([e, f]);
                open.push(f);
            }
        }
    }
    let mut spans = chosen
        .iter()
        .map(|&e| span(model, e))
        .collect::<Result<Vec<_>>>()?;
    let mut groups: Vec<Vec<Span>> = Vec::new();
    while let Some(first) = spans.pop() {
        let mut group = vec![first];
        while let Some(i) = spans.iter().position(|s| {
            group.iter().any(|g| {
                let linked = links
                    .values()
                    .any(|l| l.contains(&g.edge) && l.contains(&s.edge));
                let apart = alone.is_some_and(|e| e == g.edge || e == s.edge);
                linked && !apart && g.goes_on(s, near)
            })
        }) {
            let axis = group[0].axis;
            group.push(spans.remove(i).along(axis));
        }
        groups.push(group);
    }
    let mut runs = Vec::new();
    for group in groups {
        let about: Vec<usize> = group.iter().map(|s| s.edge).collect();
        runs.push((tool.run(group)).map_err(|e| crate::refusal::at_edges(e, about))?);
    }
    Ok((runs, links.into_keys().collect()))
}

/// A body to add or to take away for some edges.
struct Piece {
    body: Model,
    inner: bool,
    edges: Vec<usize>,
}

/// The tools for runs that do not wait for others.
fn tools(
    tool: &Tool,
    runs: &[Run],
    links: &BTreeSet<usize>,
    finish: Finish,
    guard: &mut BudgetGuard,
) -> Result<Vec<Piece>> {
    let named = |e: Error, run: &Run| crate::refusal::at_edges(e, run.edges.clone());
    let cuts = (runs.iter())
        .map(|run| {
            let finish = (run.even).map_or(finish, |radius_mm| Finish::Round { radius_mm });
            let mut cut = (run.corner.cut(finish, tool.near)).map_err(|e| named(e, run))?;
            if run.frame.turned {
                cut.settle(tool.near);
            }
            Ok(cut)
        })
        .collect::<Result<Vec<Cut>>>()?;
    strip::apart(runs, &cuts, tool.near)?;
    let tips: BTreeSet<usize> = (runs.iter())
        .flat_map(|r| r.tips)
        .filter(|v| !links.contains(v))
        .collect();
    let mut balls = BTreeMap::new();
    if let Finish::Round { radius_mm } = finish {
        for &v in &tips {
            if let Some(found) = ball::ball(tool, runs, v, radius_mm)? {
                balls.insert(v, found);
            }
        }
    }
    let mut turned = BTreeMap::new();
    for &v in tips.iter().filter(|v| !balls.contains_key(v)) {
        if let Some(found) = tool.turned_corner(runs, &cuts, v)? {
            turned.insert(v, found);
        }
    }
    let mut along = Vec::new();
    for (run, cut) in runs.iter().zip(&cuts) {
        let joined = run.tips.map(|v| links.contains(&v));
        let taken = run.tips.map(|v| {
            let ball = balls.get(&v);
            ball.and_then(|b| b.taken.get(&run.edges[0]))
                .map_or(0., |x| *x)
        });
        let body = tool.build(
            run,
            cut,
            (joined, taken),
            run.tips.map(|v| turned.contains_key(&v)),
            guard,
        );
        along.push(Piece {
            body: body.map_err(|e| named(e, run))?,
            inner: run.corner.inner,
            edges: run.edges.clone(),
        });
    }
    let at = |v: usize| -> Vec<usize> {
        let here = runs.iter().filter(|r| r.tips.contains(&v));
        here.flat_map(|r| r.edges.iter().copied()).collect()
    };
    along.extend(turned.into_iter().map(|(v, (body, inner))| Piece {
        body,
        inner,
        edges: at(v),
    }));
    // A ball comes first: the tools of its edges then end at its flat sides.
    let mut out: Vec<_> = (balls.into_iter())
        .map(|(v, b)| Piece {
            body: b.tool,
            inner: b.inner,
            edges: at(v),
        })
        .collect();
    out.extend(along);
    // Material is added first: a cut then goes through what an inner corner brought.
    out.sort_by_key(|t| !t.inner);
    Ok(out)
}

/// Finish edges and all that go on smoothly from them.
pub fn finish_edges(model: &Model, edges: &[usize], finish: Finish) -> Result<FinishedEdges> {
    model.validate()?;
    let [size, largest] = finish.sizes();
    let near = 10. * model.tolerance_mm;
    if !largest.is_finite() || size.is_nan() || size <= 16. * near {
        return Err(refused("Choose a size above the tolerance of the body"));
    }
    if edges.is_empty() {
        return Err(refused("Choose at least one edge"));
    }
    if edges.iter().collect::<BTreeSet<_>>().len() != edges.len() {
        return Err(refused("An edge is chosen twice"));
    }
    if model.bodies.len() > 1 {
        return bodies::finish(model, edges, finish);
    }
    finish_body(model, edges, finish, &[])
}

/// Finish edges of a model of one body beside others.
fn finish_body(
    model: &Model,
    edges: &[usize],
    finish: Finish,
    others: &[Model],
) -> Result<FinishedEdges> {
    let near = 10. * model.tolerance_mm;
    let budget = Budget::new(WORK, 8, u64::MAX)?;
    let mut guard = budget.guard("edge-finish");
    let mut out = model.clone();
    // Every step tells what became of the topology before it.
    let mut lineage = ChangeSet::default();
    let mut done = Vec::new();
    // The edges to finish and those of the given body that they stand for.
    let mut wanted: BTreeMap<usize, usize> = edges.iter().map(|&e| (e, e)).collect();
    let mut given = true;
    while !wanted.is_empty() {
        let own = |e: usize| {
            if given {
                return Some(e);
            }
            let known = wanted.get(&e).copied();
            known.or_else(|| stages::stands_for(model, &out, e, near))
        };
        let (next, runs, waiting) = stage(
            &out,
            &wanted,
            (finish, near, others),
            &mut lineage,
            &mut guard,
        )
        .map_err(|e| {
            let e = crate::refusal::renumber_edges(e, own);
            if given { e } else { stages::late(e, &wanted) }
        })?;
        done.extend(runs.into_iter().map(|run| {
            let edges: BTreeSet<usize> = run.edges.iter().filter_map(|e| own(*e)).collect();
            FinishedRun {
                edges: edges.into_iter().collect(),
                ..run
            }
        }));
        let after = stages::follow(&out, &next, &waiting, near)
            .map_err(|e| crate::refusal::renumber_edges(e, own))?;
        wanted = (after.into_iter())
            .filter_map(|(e, from)| Some((e, own(from)?)))
            .collect();
        given = false;
        out = next;
    }
    lineage.validate()?;
    out.1.change_set = lineage;
    if out.bodies.len() != model.bodies.len() {
        return Err(refused("The size divides the body; choose a smaller one"));
    }
    Ok(FinishedEdges {
        model: out,
        runs: done,
    })
}

/// Finish the edges that wait for no other: the new body, what was finished, and the
/// edges of the old body that waited.
fn stage(
    model: &Model,
    wanted: &BTreeMap<usize, usize>,
    (finish, near, others): (Finish, f64, &[Model]),
    lineage: &mut ChangeSet,
    guard: &mut BudgetGuard,
) -> Result<(Model, Vec<FinishedRun>, Vec<usize>)> {
    let tool = Tool {
        model,
        sites: (0..model.faces.len())
            .map(|_| std::cell::OnceCell::new())
            .collect(),
        near,
    };
    let tapered = match finish {
        Finish::Taper { from_mm, to_mm } => Some((taper::chosen(wanted)?, [from_mm, to_mm])),
        _ => None,
    };
    let edges = wanted.keys().copied();
    let (mut runs, links) = collect(&tool, edges, tapered.map(|(edge, _)| edge))?;
    if let Some(law) = tapered {
        taper::shape(&tool, &mut runs, &links, law)?;
    }
    let now = stages::first(&tool, &runs, finish)?;
    let (mut ready, mut waiting) = (Vec::new(), Vec::new());
    for (run, now) in runs.into_iter().zip(now) {
        if now {
            ready.push(run);
        } else {
            waiting.extend(run.edges);
        }
    }
    let mut out = model.clone();
    for piece in tools(&tool, &ready, &links, finish, guard)? {
        let named = |e: Error| crate::refusal::at_edges(e, piece.edges.clone());
        let operation = if piece.inner {
            bodies::hits_none(&piece.body, others).map_err(named)?;
            "union"
        } else {
            "difference"
        };
        out = boolean_by_faces(&out, &piece.body, operation).map_err(|e| {
            if is_cancelled(&e) {
                return e;
            }
            named(refused(format!(
                "The new face could not be joined to the body; choose a slightly different size or finish the edges one after another ({})",
                e.message
            )))
        })?;
        lineage.nodes.extend(&out.1.change_set.nodes);
        lineage
            .changes
            .extend(out.1.change_set.changes.iter().cloned());
    }
    let done = (ready.into_iter())
        .map(|run| FinishedRun {
            edges: run.edges,
            inner: run.corner.inner,
            closed: run.closed,
        })
        .collect();
    Ok((out, done, waiting))
}
