//! Move faces with everything smoothly joined to them. The parameters of the
//! moved faces stay as they were, so do the seams between them; their outer
//! boundary becomes the section of the new carriers with the neighbours.
use super::carry::{carry_curve, carry_surface, class_name, site};
use super::reproject::{certify, leading_away, reach, room_for, set_use, settle, wires};
use super::section::{Carrier, Section, corner};
use super::*;

type V3 = [f64; 3];
/// Face, loop and coedge.
type Use = [usize; 3];

/// Sine of the angle under which two faces count as one smooth surface. Real
/// files join roundings within a degree; what this leaves open between the
/// moved faces is measured by the proof of their common edge.
const SMOOTH: f64 = 0.0175;
/// Model tolerances between a new surface and the points it stands for.
const INSIDE: f64 = 4.;
const FIT_SHARE: f64 = 0.25;

fn refused(message: impl Into<String>) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

/// How the points of a face move.
#[derive(Clone, Copy, Debug)]
pub enum FaceShift {
    /// Along the outward normal of each point.
    Normal(f64),
    /// By one vector.
    Vector([f64; 3]),
    /// About an axis, by an angle in radians.
    Turn(Axis, f64),
}

/// Outcome of [`shift_faces`].
#[derive(Clone, Debug)]
pub struct ShiftFacesReport {
    pub model: Model,
    /// The class of the requested face.
    pub kind: &'static str,
    /// All moved faces, ascending: the requested ones and those joined smoothly.
    pub moved_faces: Vec<usize>,
    /// Edges whose curve is new.
    pub reauthored_edges: usize,
    /// The largest measured distance between a new surface and the points it
    /// stands for.
    pub max_deviation_mm: f64,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub audit: SolidAuditCertificate,
}

/// Is `face` a part of a cylinder that looks at its own axis? Such a wall moves along its
/// normal when its radius shrinks.
pub fn bore_wall(model: &Model, face: usize, budget: &Budget) -> Result<bool> {
    let Some(found) = model.faces.get(face) else {
        return Err(error(
            REPLACE_INVALID,
            format!("Face {face} is out of range"),
        ));
    };
    let surface = &found.surface;
    let shape = classify_surface(surface, model.tolerance_mm.max(1e-7), budget)?;
    let (SurfaceClass::Cylinder, Some(axis)) = (shape.class, shape.axis) else {
        return Ok(false);
    };
    let middle = section::domains(surface).map(|[a, b]| (a + b) / 2.);
    let (point, normal) = site(surface, middle)?;
    let away = sub(point, axis.point);
    let away = sub(away, mul(axis.direction, dot(away, axis.direction)));
    Ok((dot(away, normal) < 0.) != face_use_reversed(model, face))
}

/// Move `faces` and every face smoothly joined to them. The other faces keep
/// their surfaces and are continued or trimmed to the new boundary. On any
/// failure the model is unchanged.
pub fn shift_faces(
    model: &Model,
    faces: &[usize],
    shift: FaceShift,
    budget: &Budget,
) -> Result<ShiftFacesReport> {
    let snapshot = ModelSnapshot::new(model.clone())?;
    let source = snapshot.model();
    let Some(&first) = faces.first() else {
        return Err(error(REPLACE_INVALID, "No face to move"));
    };
    if let Some(face) = faces.iter().find(|&&f| f >= source.faces.len()) {
        return Err(error(
            REPLACE_INVALID,
            format!("Face {face} is out of range"),
        ));
    }
    let sane = |v: &[f64]| v.iter().all(|x| x.is_finite() && x.abs() <= 1e6);
    let valid = match &shift {
        FaceShift::Normal(d) => sane(&[*d]),
        FaceShift::Vector(v) => sane(v),
        FaceShift::Turn(axis, angle) => {
            sane(&axis.point) && sane(&[*angle]) && (norm(axis.direction) - 1.).abs() <= 1e-6
        }
    };
    let shift = match shift {
        FaceShift::Turn(axis, angle) => FaceShift::Turn(
            Axis {
                direction: mul(axis.direction, 1. / norm(axis.direction)),
                ..axis
            },
            angle,
        ),
        other => other,
    };
    if !valid {
        return Err(error(
            REPLACE_INVALID,
            "The displacement must be finite and within ±1000000 mm, an axis must have unit length",
        ));
    }
    let mut guard = budget.guard("shift-faces");
    guard.check()?;
    let mut placed = |far: f64| -> Result<_> {
        let mut work = Together::new(source, faces, (shift, far), &mut guard)?;
        work.corners(&mut guard)?;
        let staged = work.staged(&mut guard)?;
        Ok((work, staged))
    };
    // Flat neighbours are continued farther only where that is not enough: numbers on a
    // much larger plane are less exact.
    let mut found = placed(1.);
    if !matches!(shift, FaceShift::Turn(..)) {
        for far in FARTHER {
            if found.as_ref().is_err_and(|e| e.code == REPLACE_UNSUPPORTED) {
                found = placed(far).or(found);
            }
        }
    }
    let (work, (staged, changed)) = found?;
    let tally = certify(&staged, &changed, None, work.tolerance, &mut guard)?;
    let class = classify_surface(
        &source.faces[first].surface,
        source.tolerance_mm.max(1e-7),
        budget,
    )?
    .class;
    let replacement = Replacement {
        staged,
        target_kind: class_name(class),
        retrimmed_vertices: work.moved.len(),
        reauthored_edges: changed.len(),
        tally,
    };
    let moved: Vec<usize> = work.targets.keys().copied().collect();
    let done = finish(source, &moved, replacement, budget, &mut guard)?;
    Ok(ShiftFacesReport {
        model: done.model,
        kind: done.target_kind,
        moved_faces: moved,
        reauthored_edges: done.reauthored_edges,
        max_deviation_mm: work.deviation,
        volume_before_mm3: done.volume_before_mm3,
        volume_after_mm3: done.volume_after_mm3,
        audit: done.audit,
    })
}

/// Widths by which flat neighbours are continued for a face that moves far.
const FARTHER: [f64; 2] = [8., 100.];

struct Together<'a> {
    source: &'a Model,
    uses: BTreeMap<usize, Vec<Use>>,
    /// The source with the new surfaces and the seams between them on their
    /// new places, not yet trimmed.
    base: Model,
    targets: BTreeMap<usize, Carrier>,
    beside: BTreeMap<usize, Carrier>,
    /// Edges sought anew, with the use of the moved face and of the neighbour,
    /// which may have moved as well.
    rims: BTreeMap<usize, [Use; 2]>,
    /// Edges between two moved faces that go with them.
    seams: BTreeSet<usize>,
    moved: super::reproject::Places,
    shares: BTreeMap<usize, [f64; 2]>,
    tolerance: f64,
    deviation: f64,
    far: f64,
}

impl<'a> Together<'a> {
    fn new(
        source: &'a Model,
        faces: &[usize],
        (shift, far): (FaceShift, f64),
        guard: &mut BudgetGuard,
    ) -> Result<Self> {
        let uses = uses(source);
        let group = smooth_group(source, faces, &uses, guard)?;
        let tips = match shift {
            FaceShift::Normal(d) => tips_along(source, &group, d, &uses, guard)?,
            _ => BTreeMap::new(),
        };
        let mut base = source.clone();
        let (mut targets, mut beside) = (BTreeMap::new(), BTreeMap::new());
        let mut deviation = 0f64;
        for &f in &group {
            let sign = if face_use_reversed(source, f) {
                -1.
            } else {
                1.
            };
            let shift = tips.get(&f).map_or(shift, |v| FaceShift::Vector(*v));
            let image = |p: V3, n: V3| match shift {
                FaceShift::Normal(d) => add(p, mul(n, d * sign)),
                FaceShift::Vector(v) => add(p, v),
                FaceShift::Turn(axis, angle) => rotate_point(&axis, angle, p),
            };
            // A turned surface shows another normal, a parallel one the same.
            let turned = matches!(shift, FaceShift::Turn(..));
            let old = &source.faces[f].surface;
            let new = if turned || matches!(shift, FaceShift::Vector(_)) {
                let mut new = old.clone();
                for p in new.control_points.iter_mut().flatten() {
                    *p = image([p[0], p[1], p[2]], [0.; 3]).to_vec();
                }
                new
            } else {
                let (new, off) = carry_surface(old, source.tolerance_mm * INSIDE, guard, &image)?;
                deviation = deviation.max(off);
                new
            };
            targets.insert(f, Carrier::reaching(&new, far)?);
            base.faces[f].surface = new;
        }
        let (mut rims, mut seams) = (BTreeMap::new(), BTreeSet::new());
        for (&edge, uses) in &uses {
            let &[one, two] = &uses[..] else {
                if uses.iter().any(|u| group.contains(&u[0])) && !source.edges[edge].degenerate {
                    return Err(refused(format!(
                        "Edge {edge} joins {} faces instead of two",
                        uses.len()
                    )));
                }
                if uses.iter().any(|u| group.contains(&u[0])) {
                    seams.insert(edge);
                }
                continue;
            };
            match [one, two].map(|u| group.contains(&u[0])) {
                // Along their normals two faces under an angle part or cross.
                [true, true]
                    if matches!(shift, FaceShift::Normal(_)) && !smooth(source, one, two)? =>
                {
                    rims.insert(edge, [one, two]);
                }
                [true, true] => {
                    seams.insert(edge);
                }
                [false, false] => {}
                [own, _] => {
                    let pair = if own { [one, two] } else { [two, one] };
                    let other = pair[1][0];
                    if let std::collections::btree_map::Entry::Vacant(slot) = beside.entry(other) {
                        slot.insert(Carrier::reaching(&source.faces[other].surface, far)?);
                    }
                    rims.insert(edge, pair);
                }
            }
        }
        let mut work = Self {
            uses,
            source,
            base,
            targets,
            beside,
            rims,
            seams,
            moved: BTreeMap::new(),
            shares: BTreeMap::new(),
            tolerance: source.tolerance_mm * 8.,
            deviation,
            far,
        };
        for &edge in &work.seams {
            guard.tick()?;
            work.base.edges[edge].curve = work.seam(edge, work.uses[&edge][0], guard)?;
        }
        Ok(work)
    }

    /// The seam on its new place, over the old parameters.
    fn seam(&self, edge: usize, [f, wire, slot]: Use, guard: &mut BudgetGuard) -> Result<Curve> {
        let record = &self.source.edges[edge];
        let [a, b] = record.curve.domain();
        let coedge = &self.source.loops[wire].coedges[slot];
        let along = self.source.coedge_uv_sampler(coedge)?;
        let target = &self.targets[&f];
        let image = |t: f64| {
            let share = if t == b { 1. } else { (t - a) / (b - a) };
            target.point(along(if coedge.reversed { 1. - share } else { share })?)
        };
        if record.degenerate {
            let (start, end) = (image(a)?, image(b)?);
            if dist(start, end) > self.source.tolerance_mm
                || dist(start, image(a.midpoint(b))?) > self.source.tolerance_mm
            {
                return Err(refused(format!("The tip at edge {edge} would open")));
            }
            let mut curve = record.curve.clone();
            for p in &mut curve.control_points {
                *p = start.to_vec();
            }
            return Ok(curve);
        }
        carry_curve(
            &record.curve,
            self.source.tolerance_mm * FIT_SHARE,
            guard,
            &image,
        )
        .map_err(|e| error(e.code, format!("Edge {edge}: {}", e.message)))
    }

    /// Parameters of an end of an edge on one of its faces.
    fn end_uv(&self, [_, wire, slot]: Use, end: usize) -> Result<[f64; 2]> {
        let coedge = &self.source.loops[wire].coedges[slot];
        let end = end as f64;
        self.source.coedge_uv_sampler(coedge)?(if coedge.reversed { 1. - end } else { end })
    }

    fn corners(&mut self, guard: &mut BudgetGuard) -> Result<()> {
        let mut around: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for &e in self.rims.keys().chain(&self.seams) {
            for v in self.source.edges[e].vertices {
                around.entry(v).or_default();
            }
        }
        for (e, edge) in self.source.edges.iter().enumerate() {
            for (end, v) in edge.vertices.iter().enumerate() {
                if let Some(list) = around.get_mut(v) {
                    list.push((e, end));
                }
            }
        }
        for (v, edges) in around {
            guard.tick()?;
            let place = self.corner(v, &edges)?;
            self.moved.insert(v, (place, [0.; 2]));
        }
        if let Some((e, _)) = self.shares.iter().find(|(_, [low, high])| low >= high) {
            return Err(refused(format!("Edge {e} would disappear")));
        }
        Ok(())
    }

    fn carrier(&self, face: usize) -> &Carrier {
        self.targets
            .get(&face)
            .unwrap_or_else(|| &self.beside[&face])
    }

    /// The faces whose new place an edge between other faces runs into, given
    /// the boundary around its end.
    fn goals(&self, edge: usize, rims: &[[Use; 2]]) -> BTreeSet<usize> {
        let mut goals = BTreeSet::new();
        for &[[own, ..], [other, ..]] in rims {
            let both = self.targets.contains_key(&other);
            if !self.seams.contains(&edge) {
                goals.insert(own);
                goals.extend(both.then_some(other));
            } else if !both {
                goals.insert(other);
            } else {
                let beside = &self.uses[&edge];
                match [own, other].map(|f| beside.iter().any(|u| u[0] == f)) {
                    [true, false] => goals.insert(other),
                    [false, true] => goals.insert(own),
                    _ => false,
                };
            }
        }
        goals
    }

    /// A corner between faces that all meet in new edges.
    fn crossing(&self, v: usize, edges: &[(usize, usize)]) -> Result<Option<V3>> {
        let mut around: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
        for &(e, end) in edges {
            for &side in self.rims.get(&e).into_iter().flatten() {
                around.insert(side[0], self.end_uv(side, end)?);
            }
        }
        let faces: Vec<(&Carrier, [f64; 2])> = (around.iter())
            .map(|(&f, &uv)| (self.carrier(f), uv))
            .collect();
        let [one, two, three, rest @ ..] = &faces[..] else {
            return Ok(None);
        };
        let place = corner([*one, *two, *three])?;
        for (carrier, uv) in rest {
            let [u, _] = carrier.foot(place, [0.; 3], *uv)?;
            self.same_corner(v, carrier.point(u)?, place)?;
        }
        Ok(Some(place))
    }

    fn same_corner(&self, v: usize, one: V3, two: V3) -> Result<()> {
        let apart = dist(one, two);
        if apart <= self.source.tolerance_mm {
            return Ok(());
        }
        Err(refused(format!(
            "The faces around vertex {v} have no common corner any more: {apart} mm apart"
        )))
    }

    /// The new place of a corner: where the seams between moved faces and the
    /// edges between the others end at the new boundary.
    fn corner(&mut self, v: usize, edges: &[(usize, usize)]) -> Result<V3> {
        let rims: Vec<[Use; 2]> = (edges.iter())
            .filter_map(|(e, _)| self.rims.get(e).copied())
            .collect();
        let mut place: Option<V3> = None;
        for &(e, end) in edges {
            if self.rims.contains_key(&e) || self.source.edges[e].degenerate {
                continue;
            }
            let curve = &self.base.edges[e].curve;
            let mut ends = Vec::new();
            if rims.is_empty() {
                let last = curve.control_points.len() - 1;
                let p = &curve.control_points[[0, last][end]];
                ends.push((end as f64, [p[0], p[1], p[2]]));
            }
            for face in self.goals(e, &rims) {
                let goal = self.carrier(face);
                let (share, uv) = reach(curve, end, goal, self.far)?.ok_or_else(|| {
                    refused(format!(
                        "Edge {e} does not reach the new boundary at face {face}"
                    ))
                })?;
                ends.push((share, goal.jet(uv)?[0]));
            }
            for (share, point) in ends {
                match place {
                    Some(first) => self.same_corner(v, first, point)?,
                    None => place = Some(point),
                }
                if !rims.is_empty() {
                    self.shares.entry(e).or_insert([0., 1.])[end] = share;
                }
            }
        }
        if let Some(place) = place {
            return Ok(place);
        }
        if let Some(place) = self.crossing(v, edges)? {
            return Ok(place);
        }
        // A corner on one edge only, or a tip without edges.
        let Some(&(e, end)) = edges.first() else {
            return Err(refused(format!("Vertex {v} has no edges")));
        };
        let Some(&[own, other]) = self.rims.get(&e) else {
            let p = &self.base.edges[e].curve.control_points[0];
            return Ok([p[0], p[1], p[2]]);
        };
        let mut section = self.between(e, [[0.; 3]; 2]);
        let start = [self.end_uv(own, end)?, self.end_uv(other, end)?];
        let t = section.old.domain()[end];
        Ok(section.station(t, Some(start))?.0)
    }

    fn between(&self, edge: usize, shift: [V3; 2]) -> Section<'_> {
        let [own, other] = self.rims[&edge];
        Section {
            carriers: [self.carrier(own[0]), self.carrier(other[0])],
            old: &self.source.edges[edge].curve,
            shift,
            common: [0.; 3],
            stations: Vec::new(),
            touches: Vec::new(),
        }
    }

    /// A boundary edge and its two pcurves, in the direction of the old edge.
    fn rim(&self, edge: usize, guard: &mut BudgetGuard) -> Result<[Curve; 3]> {
        let named = |e: Error| error(e.code, format!("Edge {edge}: {}", e.message));
        let vertices = self.source.edges[edge].vertices;
        let ends = vertices.map(|v| self.moved[&v].0);
        let shift = [0, 1].map(|i| sub(ends[i], self.source.vertices[vertices[i]].point));
        let [own, other] = self.rims[&edge];
        let mut section = self.between(edge, shift);
        let target = section.carriers[0];
        let start = target.foot(ends[0], [0.; 3], self.end_uv(own, 0)?)?[0];
        section
            .walk([start, self.end_uv(other, 0)?], guard)
            .map_err(named)?;
        for (station, place) in [(0, ends[0]), (section.stations.len() - 1, ends[1])] {
            let arrived = target.jet(section.stations[station].uv[0])?[0];
            if dist(arrived, place) > self.tolerance {
                return Err(refused(format!(
                    "Edge {edge} does not lead to its end on the moved face"
                )));
            }
        }
        let fine = self.source.tolerance_mm * FIT_SHARE;
        let curve = section.curve(ends, fine, guard).map_err(named)?;
        let [own, other] =
            [0, 1].map(|side| section.pcurve(&curve, side, fine, guard).map_err(named));
        Ok([curve, own?, other?])
    }

    fn staged(&self, guard: &mut BudgetGuard) -> Result<(Model, BTreeSet<usize>)> {
        let mut staged = self.base.clone();
        let mut touched = leading_away(&self.base, &mut staged, &self.shares, &self.moved, guard)?;
        touched.extend(self.targets.keys());
        for (&edge, &[own, other]) in &self.rims {
            let [curve, along_own, along_other] = self.rim(edge, guard)?;
            staged.edges[edge].curve = curve;
            set_use(&mut staged, own[1], own[2], along_own)?;
            set_use(&mut staged, other[1], other[2], along_other)?;
            touched.insert(other[0]);
        }
        for (&v, &(point, _)) in &self.moved {
            staged.vertices[v].point = point;
        }
        for edge in staged.edges.iter_mut().filter(|e| e.degenerate) {
            if let Some((point, _)) = self.moved.get(&edge.vertices[0]) {
                for p in &mut edge.curve.control_points {
                    *p = point.to_vec();
                }
            }
        }
        let fresh = (self.rims.keys())
            .chain(self.shares.keys())
            .copied()
            .collect();
        for f in touched {
            settle(&mut staged, f, &fresh);
            staged.faces[f].surface = room_for(&staged, f, None, f)?;
            collapse(&mut staged, f);
        }
        let changed = (self.rims.keys())
            .chain(&self.seams)
            .chain(self.shares.keys())
            .copied()
            .collect();
        Ok((staged, changed))
    }
}

/// Trimming a surface rounds the points of a pole; they are one point.
fn collapse(staged: &mut Model, face: usize) {
    let poles: Vec<V3> = wires(&staged.faces[face])
        .flat_map(|wire| &staged.loops[wire].coedges)
        .map(|coedge| &staged.edges[coedge.edge])
        .filter(|edge| edge.degenerate)
        .map(|edge| staged.vertices[edge.vertices[0]].point)
        .collect();
    let near = staged.tolerance_mm * FIT_SHARE;
    let net = &mut staged.faces[face].surface.control_points;
    let (nu, nv) = (net.len(), net[0].len());
    for pole in poles {
        let is_pole = |p: &[f64]| dist([p[0], p[1], p[2]], pole) <= near;
        for i in [0, nu - 1] {
            if net[i].iter().all(|p| is_pole(p)) {
                net[i].fill(pole.to_vec());
            }
        }
        for j in [0, nv - 1] {
            if net.iter().all(|row| is_pole(&row[j])) {
                net.iter_mut().for_each(|row| row[j] = pole.to_vec());
            }
        }
    }
}

fn uses(source: &Model) -> BTreeMap<usize, Vec<Use>> {
    let mut uses: BTreeMap<usize, Vec<Use>> = BTreeMap::new();
    for (f, record) in source.faces.iter().enumerate() {
        for wire in wires(record) {
            for (slot, coedge) in source.loops[wire].coedges.iter().enumerate() {
                uses.entry(coedge.edge).or_default().push([f, wire, slot]);
            }
        }
    }
    uses
}

/// Cones with their tip on the body: the parallel cone is the same one moved
/// along the axis, and has a tip again. By face, how far it moves.
fn tips_along(
    source: &Model,
    group: &BTreeSet<usize>,
    distance: f64,
    uses: &BTreeMap<usize, Vec<Use>>,
    guard: &mut BudgetGuard,
) -> Result<BTreeMap<usize, V3>> {
    let mut found = BTreeMap::new();
    for (_, uses_here) in uses.iter().filter(|(e, _)| source.edges[**e].degenerate) {
        for &[f, ..] in uses_here {
            if !group.contains(&f) || found.contains_key(&f) {
                continue;
            }
            // Together with the faces that continue the cone, if these are the same one.
            let around = smooth_group(source, &[f], uses, guard)?;
            let ways = (around.iter())
                .map(|&f| cone_shift(source, f, distance, guard))
                .collect::<Result<Vec<_>>>()?;
            let Some(ways) = ways.into_iter().collect::<Option<Vec<V3>>>() else {
                continue;
            };
            if (ways.iter()).all(|way| dist(*way, ways[0]) <= source.tolerance_mm) {
                found.extend(around.into_iter().map(|f| (f, ways[0])));
            }
        }
    }
    Ok(found)
}

fn cone_shift(
    source: &Model,
    face: usize,
    distance: f64,
    guard: &mut BudgetGuard,
) -> Result<Option<V3>> {
    guard.tick()?;
    let surface = &source.faces[face].surface;
    let budget = Budget::new(1_000_000, 8, 10_000)?;
    let class = classify_surface(surface, source.tolerance_mm.max(1e-7), &budget)?;
    let (SurfaceClass::Cone, Some(axis)) = (class.class, class.axis) else {
        return Ok(None);
    };
    let [[a, b], [c, d]] = super::section::domains(surface);
    let (_, normal) = site(surface, [a + 0.3 * (b - a), c + 0.4 * (d - c)])?;
    let sign = if face_use_reversed(source, face) {
        -1.
    } else {
        1.
    };
    let slope = dot(normal, axis.direction) * sign;
    Ok(Some(mul(axis.direction, distance / slope)))
}

/// The faces and everything that continues them without an edge to feel.
fn smooth_group(
    source: &Model,
    faces: &[usize],
    uses: &BTreeMap<usize, Vec<Use>>,
    guard: &mut BudgetGuard,
) -> Result<BTreeSet<usize>> {
    let mut group: BTreeSet<usize> = faces.iter().copied().collect();
    let mut open = faces.to_vec();
    while let Some(f) = open.pop() {
        for wire in wires(&source.faces[f]) {
            for coedge in &source.loops[wire].coedges {
                guard.tick()?;
                let [one, two] = uses[&coedge.edge][..] else {
                    continue;
                };
                let other = if one[0] == f { two[0] } else { one[0] };
                if !group.contains(&other) && smooth(source, one, two)? {
                    group.insert(other);
                    open.push(other);
                }
            }
        }
    }
    Ok(group)
}

fn smooth(source: &Model, one: Use, two: Use) -> Result<bool> {
    let normal = |[f, wire, slot]: Use, share: f64| -> Result<V3> {
        let coedge = &source.loops[wire].coedges[slot];
        let along = if coedge.reversed { 1. - share } else { share };
        let uv = source.coedge_uv_sampler(coedge)?(along)?;
        let (_, normal) = site(&source.faces[f].surface, uv)?;
        let sign = if face_use_reversed(source, f) {
            -1.
        } else {
            1.
        };
        Ok(mul(normal, sign))
    };
    for share in [0.13, 0.38, 0.61, 0.87] {
        let (a, b) = (normal(one, share)?, normal(two, share)?);
        if dot(a, b) <= 0. || norm(cross(a, b)) > SMOOTH {
            return Ok(false);
        }
    }
    Ok(true)
}
