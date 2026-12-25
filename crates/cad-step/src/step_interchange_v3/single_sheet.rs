//! Brings every imported face onto one sheet of its chart.
//!
//! A file without parameter curves says nothing about seams: a loop may run on past the end
//! of a closed chart, a band is two separate rings, a ball cap is one ring without its pole.
//! All of them are valid boundaries, but meshes, volumes and booleans work on a region with
//! one outer loop inside the chart. The seam moves to where no loop crosses it, and a ring is
//! opened there by an edge that lies on the surface.
use super::*;
use nurbs_core::surface::Axis;

const SNAP: f64 = 1e-9;
/// Seams tried between the authored vertices when none of those is free.
const TRIES: usize = 32;
/// Share of the chart below which a new edge would be shorter than the file is accurate.
const LEAST_STEP: f64 = 1e-6;

#[derive(Clone, Copy)]
struct Crossing {
    coedge: usize,
    /// Share of the parameter curve that lies before the crossing.
    at: f64,
    /// Position along the seam.
    along: f64,
}

impl Crossing {
    fn is_vertex(&self) -> bool {
        self.at == 0.
    }
}

/// A ring to open, and where its seam leads to.
struct Cut {
    ring: usize,
    /// The other ring of a band; a cap ends at its pole.
    mate: Option<usize>,
    seam: f64,
}

fn domain(s: &Surface, k: usize) -> [f64; 2] {
    if k == 0 {
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]]
    } else {
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]]
    }
}

fn distance(p: &[f64], q: &[f64]) -> f64 {
    p.iter().zip(q).fold(0_f64, |sum, (x, y)| sum.hypot(x - y))
}

/// Start the closed axis at `start` and keep its parameter interval.
fn reseam(s: &Surface, k: usize, start: f64) -> Result<Surface> {
    let [low, high] = domain(s, k);
    if start == low {
        return Ok(s.clone());
    }
    let axis = if k == 0 { Axis::U } else { Axis::V };
    s.edit_axis(axis, |c| {
        let quarter = (high - low) / 4.;
        let turns = ((start - low) / quarter).round();
        let circle = c.degree == 2
            && c.control_points.len() == 9
            && (0..4).all(|i| (0..2).all(|j| (c.knots[3 + 2 * i + j] - low - quarter * (i + 1) as f64).abs() <= SNAP))
            && (0..9).all(|i| c.weights[i] == c.weights[i % 2]);
        if circle && (start - low - turns * quarter).abs() <= SNAP {
            // A circle repeats every quarter, so this only reorders its poles.
            let mut turned = c.clone();
            for i in 0..9 {
                turned.control_points[i] = c.control_points[(i % 8 + 2 * turns as usize) % 8].clone();
            }
            return Ok(turned);
        }
        let [mut head, mut tail] = c.split(start)?;
        // Homogeneous scale of the two pieces is the same: both come from one curve.
        let degree = c.degree;
        tail.knots.iter_mut().for_each(|x| *x += low - start);
        head.knots.iter_mut().for_each(|x| *x += high - start);
        let joint = head.knots[0];
        tail.knots.truncate(tail.knots.len() - degree - 1);
        tail.knots.extend(std::iter::repeat_n(joint, degree));
        tail.knots.extend(&head.knots[degree + 1..]);
        for x in tail.knots.iter_mut() {
            for end in [low, high] {
                if (*x - end).abs() <= SNAP * 1e-3 {
                    *x = end;
                }
            }
        }
        tail.control_points.extend(head.control_points.drain(1..));
        tail.weights.extend(head.weights.drain(1..));
        Ok(tail)
    })
}

/// The first line of the surface across axis `k`, between two positions along it.
fn first_line(s: &Surface, k: usize, [from, to]: [f64; 2]) -> Result<Curve> {
    let line = if k == 0 {
        Curve {
            degree: s.degree_v,
            knots: s.knots_v.clone(),
            control_points: s.control_points[0].clone(),
            weights: s.weights[0].clone(),
            periodic: false,
        }
    } else {
        Curve {
            degree: s.degree_u,
            knots: s.knots_u.clone(),
            control_points: s.control_points.iter().map(|row| row[0].clone()).collect(),
            weights: s.weights.iter().map(|row| row[0]).collect(),
            periodic: false,
        }
    };
    line.trim(from, to)
}

fn point(k: usize, across: f64, along: f64) -> [f64; 2] {
    if k == 0 { [across, along] } else { [along, across] }
}

fn shift(coedge: &mut Coedge, k: usize, by: f64) {
    if by != 0. {
        coedge.pcurve.control_points.iter_mut().for_each(|p| p[k] += by);
    }
}

impl DirectBuilder<'_> {
    pub(super) fn single_sheets(&mut self) -> Result<()> {
        for face in 0..self.faces.len() {
            let (_, a) = call(self.entities, self.face_entity[face])?;
            let s = &self.faces[face].surface;
            if s.periodic_u || s.periodic_v || name(a).is_some_and(|n| identity_payload(n).is_some()) {
                continue;
            }
            // Both directions first: a seam or a pole edge added below is not a file trim.
            (0..2).for_each(|k| self.settle_on_knots(face, k));
            for k in 0..2 {
                self.single_sheet(face, k)?;
                self.settle_on_knots(face, 1 - k);
            }
        }
        self.drop_unused_loops();
        Ok(())
    }

    /// Whole laps of a loop around axis `k`; nothing when it does not close up.
    fn laps(&self, wire: usize, k: usize, period: f64) -> Result<Option<f64>> {
        let mut travel = 0.;
        for c in &self.loops[wire].coedges {
            travel += parameter_edges::uv(c, true)?[k] - parameter_edges::uv(c, false)?[k];
        }
        let laps = (travel / period).round();
        Ok(((travel / period - laps).abs() <= 1e-6).then_some(laps))
    }

    /// Height of the apex of a cone whose face is bounded by a single ring around it.
    pub(super) fn tip_inside(&self, wires: &[usize], sid: usize, s: &Surface) -> Result<Option<f64>> {
        let [low, high] = domain(s, 0);
        let mut rings = 0;
        for &wire in wires {
            let Some(laps) = self.laps(wire, 0, high - low)? else { return Ok(None) };
            rings += usize::from(laps != 0.);
        }
        if rings != 1 {
            return Ok(None);
        }
        let parts = components(self.entities, sid)?;
        let [("CONICAL_SURFACE", [_, _, radius, angle])] = parts.as_slice() else { return Ok(None) };
        let slope = number(angle, "cone semi-angle")?.tan();
        Ok((slope.abs() > 1e-12).then_some(-number(radius, "cone radius")? * self.scale / slope))
    }

    fn width(&self, face: usize, k: usize) -> f64 {
        let [low, high] = domain(&self.faces[face].surface, k);
        high - low
    }

    fn wires(&self, face: usize) -> Vec<usize> {
        let face = &self.faces[face];
        std::iter::once(face.outer).chain(face.holes.iter().copied()).collect()
    }

    fn single_sheet(&mut self, face: usize, k: usize) -> Result<()> {
        let s = &self.faces[face].surface;
        if !(if k == 0 { s.closed_u() } else { s.closed_v() }) {
            return Ok(());
        }
        let [low, high] = domain(s, k);
        let period = high - low;
        let mut rings = Vec::new();
        for wire in self.wires(face) {
            let Some(laps) = self.laps(wire, k, period)?.filter(|laps| laps.abs() <= 1.) else { return Ok(()) };
            if laps != 0. {
                // The face lies to the left of its loops.
                rings.push((wire, if k == 0 { laps } else { -laps }));
            }
        }
        match rings[..] {
            [] => self.move_seam(face, k),
            [(ring, _)] => self.open_ring(face, k, ring, None),
            [(a, side), (b, other)] if side == -other => {
                let [ring, mate] = if side > 0. { [a, b] } else { [b, a] };
                self.open_ring(face, k, ring, Some(mate))
            }
            _ => Ok(()),
        }
    }

    /// A trim that follows a knot line of its surface must not weave across it by rounding.
    fn settle_on_knots(&mut self, face: usize, k: usize) {
        let s = &self.faces[face].surface;
        let mut knots = if k == 0 { s.knots_u.clone() } else { s.knots_v.clone() };
        knots.dedup();
        let near = 1e-13 * (knots[knots.len() - 1] - knots[0]);
        for wire in self.wires(face) {
            if self.loops[wire].coedges.iter().any(|c| !self.rebuilt_trims.contains(&c.edge)) {
                continue;
            }
            for p in self.loops[wire].coedges.iter_mut().flat_map(|c| &mut c.pcurve.control_points) {
                if let Some(knot) = knots.iter().find(|knot| (p[k] - *knot).abs() <= near) {
                    p[k] = *knot;
                }
            }
        }
    }

    /// No ring: a seam beside the loops is enough.
    fn move_seam(&mut self, face: usize, k: usize) -> Result<()> {
        let [low, high] = domain(&self.faces[face].surface, k);
        let period = high - low;
        let slack = SNAP * period;
        let wires = self.wires(face);
        if wires.iter().all(|&w| {
            let [a, b] = self.range(w, k);
            a >= low - slack && b <= high + slack
        }) {
            return Ok(());
        }
        let [a, b] = self.range(wires[0], k);
        if b - a > period + slack {
            return Ok(());
        }
        for &hole in &wires[1..] {
            let [c, d] = self.range(hole, k);
            let laps = ((a + b - c - d) / 2. / period).round() * period;
            if c + laps < a - slack || d + laps > b + slack {
                return Ok(());
            }
            self.loops[hole].coedges.iter_mut().for_each(|c| shift(c, k, laps));
        }
        self.start_beside(face, k, [a, b])
    }

    fn range(&self, wire: usize, k: usize) -> [f64; 2] {
        let ring = &self.loops[wire].coedges;
        ring.iter()
            .flat_map(|c| &c.pcurve.control_points)
            .fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| [r[0].min(p[k]), r[1].max(p[k])])
    }

    /// Put the seam outside `range`, which is no wider than one period.
    fn start_beside(&mut self, face: usize, k: usize, [a, b]: [f64; 2]) -> Result<()> {
        let [low, high] = domain(&self.faces[face].surface, k);
        let period = high - low;
        let slack = SNAP * period;
        let free = [b - period, a];
        let quarters = (-8..=8).map(|i| low + f64::from(i) * period / 4.);
        let mut seams = quarters.filter(|x| *x >= free[0] - slack && *x <= free[1] + slack).collect::<Vec<_>>();
        seams.sort_by_key(|x| ((x - low).rem_euclid(period) != 0., (x - low).abs() > period));
        let seam = seams.first().copied().unwrap_or((free[0] + free[1]) / 2.);
        self.start_at(face, k, seam)
    }

    /// Start the chart at `seam` and bring the loops along.
    fn start_at(&mut self, face: usize, k: usize, seam: f64) -> Result<()> {
        let s = &self.faces[face].surface;
        let [low, high] = domain(s, k);
        let period = high - low;
        let laps = ((seam - low) / period + SNAP).floor() * period;
        let start = if (seam - laps - low).abs() <= SNAP * period { low } else { seam - laps };
        let turned = reseam(s, k, start)?;
        self.faces[face].surface = turned;
        for wire in self.wires(face) {
            for coedge in &mut self.loops[wire].coedges {
                shift(coedge, k, low - seam);
                for p in &mut coedge.pcurve.control_points {
                    for end in [low, high] {
                        if (p[k] - end).abs() <= SNAP * period {
                            p[k] = end;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The band between two rings of a torus can lie across the seam of its other axis.
    fn stack_rings(&mut self, face: usize, k: usize, ring: usize, mate: usize) -> Result<()> {
        let s = &self.faces[face].surface;
        if !(if k == 0 { s.closed_u() } else { s.closed_v() }) {
            return Ok(());
        }
        let [low, high] = domain(s, k);
        let period = high - low;
        let middle = |r: [f64; 2]| (r[0] + r[1]) / 2.;
        let gap = middle(self.range(mate, k)) - middle(self.range(ring, k));
        let laps = -(gap / period).floor() * period;
        self.loops[mate].coedges.iter_mut().for_each(|c| shift(c, k, laps));
        let (r, m) = (self.range(ring, k), self.range(mate, k));
        let range = [r[0].min(m[0]), r[1].max(m[1])];
        let slack = SNAP * period;
        if range[0] >= low - slack && range[1] <= high + slack || range[1] - range[0] > period + slack {
            return Ok(());
        }
        self.start_beside(face, k, range)
    }

    /// Where the loop meets the line `seam` of axis `k`, or nothing when it runs along it.
    fn crossings(&self, face: usize, wire: usize, k: usize, seam: f64) -> Result<Option<Vec<Crossing>>> {
        let s = &self.faces[face].surface;
        let [low, high] = domain(s, k);
        let period = high - low;
        let mut found = Vec::new();
        for (coedge, c) in self.loops[wire].coedges.iter().enumerate() {
            let [a, b] = c.pcurve.domain();
            let spans = c.pcurve.knots.windows(2).filter(|w| w[0] < w[1]).count();
            let steps = (16 * spans).min(1024);
            let sampler = nurbs_core::curve::CurveSampler::new(&c.pcurve)?;
            let look = |i: f64| -> Result<(f64, f64)> {
                let p = sampler.evaluate((a + (b - a) * i).min(b))?.point;
                let turn = (p[k] - seam) / period;
                let near = turn.round();
                Ok((if (turn - near).abs() <= SNAP { near } else { turn }, p[1 - k]))
            };
            let mut before = look(0.)?;
            for i in 0..steps {
                let (from, to) = (i as f64 / steps as f64, (i + 1) as f64 / steps as f64);
                let after = look(to)?;
                if before.0 == before.0.round() {
                    if after.0 == before.0 {
                        return Ok(None);
                    }
                    found.push(Crossing { coedge, at: from, along: before.1 });
                }
                let line = before.0.min(after.0).floor() + 1.;
                if line < before.0.max(after.0) && before.0.min(after.0) < line {
                    let (mut left, mut right) = (from, to);
                    for _ in 0..60 {
                        let middle = (left + right) / 2.;
                        if (look(middle)?.0 < line) == (before.0 < line) { left = middle } else { right = middle }
                    }
                    found.push(Crossing { coedge, at: right, along: look(right)?.1 });
                }
                before = after;
            }
        }
        // A crossing within the accuracy of the file next to a vertex is that vertex.
        let ring = &self.loops[wire].coedges;
        for crossing in found.iter_mut().filter(|crossing| !crossing.is_vertex()) {
            let next = (crossing.coedge + 1) % ring.len();
            for coedge in [crossing.coedge, next] {
                let c = &ring[coedge];
                let start = parameter_edges::uv(c, false)?;
                let beside = point(k, start[k] + (seam - start[k]) - ((seam - start[k]) / period).round() * period, start[1 - k]);
                let apart = distance(&s.evaluate_across_seam(start[0], start[1])?.point, &s.evaluate_across_seam(beside[0], beside[1])?.point);
                let reach = self.tolerance_mm.clamp(1e-9, 1e-2);
                if (crossing.along - start[1 - k]).abs() <= LEAST_STEP * (self.width(face, 1 - k)) && apart <= reach {
                    *crossing = Crossing { coedge, at: 0., along: start[1 - k] };
                    break;
                }
            }
        }
        Ok(Some(found))
    }

    /// Row of the chart where the face around a single ring ends in one point.
    fn pole(&self, face: usize, k: usize, high_side: bool) -> Option<(usize, f64)> {
        let s = &self.faces[face].surface;
        let count = if k == 0 { s.control_points[0].len() } else { s.control_points.len() };
        let row = if high_side { count - 1 } else { 0 };
        let at = |i: usize| if k == 0 { &s.control_points[i][row] } else { &s.control_points[row][i] };
        let across = if k == 0 { s.control_points.len() } else { s.control_points[0].len() };
        let collapsed = (1..across).all(|i| distance(at(i), at(0)) <= SNAP);
        collapsed.then(|| (row, domain(s, 1 - k)[usize::from(high_side)]))
    }

    /// The crossings of both rings when a seam at `seam` stays clear of everything else.
    fn seam_ends(&self, face: usize, k: usize, cut: &Cut) -> Result<Option<Vec<Crossing>>> {
        let mut ends = Vec::new();
        for wire in self.wires(face) {
            let Some(met) = self.crossings(face, wire, k, cut.seam)? else { return Ok(None) };
            if wire == cut.ring {
                let [one] = met[..] else { return Ok(None) };
                ends.insert(0, one);
            } else if Some(wire) == cut.mate {
                let [one] = met[..] else { return Ok(None) };
                ends.push(one);
            } else if !met.is_empty() {
                return Ok(None);
            }
        }
        let ordered = ends.len() == 1 || ends[0].along < ends[1].along;
        Ok(ordered.then_some(ends))
    }

    fn open_ring(&mut self, face: usize, k: usize, ring: usize, mate: Option<usize>) -> Result<()> {
        let [low, high] = domain(&self.faces[face].surface, k);
        let period = high - low;
        let turn = self.laps(ring, k, period)?.unwrap_or(0.) * period;
        let pole = if mate.is_some() {
            None
        } else {
            let Some(pole) = self.pole(face, k, (turn > 0.) == (k == 0)) else { return Ok(()) };
            Some(pole)
        };
        if let Some(mate) = mate {
            self.stack_rings(face, 1 - k, ring, mate)?;
        }
        let mut seams = Vec::new();
        for wire in std::iter::once(ring).chain(mate) {
            for c in &self.loops[wire].coedges {
                seams.push(parameter_edges::uv(c, false)?[k]);
            }
        }
        seams.extend((0..TRIES).map(|i| low + period * i as f64 / TRIES as f64));
        // Fewest new vertices first, then an unchanged pattern of the surface poles.
        let mut best: Option<((usize, bool), Cut)> = None;
        for seam in seams {
            let cut = Cut { ring, mate, seam };
            let Some(ends) = self.seam_ends(face, k, &cut)? else { continue };
            let quarters = (seam - low) / period * 4.;
            let cost = (ends.iter().filter(|end| !end.is_vertex()).count(), (quarters - quarters.round()).abs() > SNAP);
            if best.as_ref().is_none_or(|(least, _)| cost < *least) {
                best = Some((cost, cut));
            }
        }
        let Some((_, cut)) = best else { return Ok(()) };
        for wire in std::iter::once(ring).chain(mate) {
            if let Some(met) = self.crossings(face, wire, k, cut.seam)?
                && let [one] = met[..]
                && !one.is_vertex()
            {
                self.split_edge(wire, one)?;
            }
        }
        let Some(ends) = self.seam_ends(face, k, &cut)? else { return Ok(()) };
        if ends.iter().any(|end| !end.is_vertex()) {
            return Err(refuse("STEP seam does not start at a vertex"));
        }
        // Each ring starts at the seam and runs through one period, the mate backwards.
        for (wire, end) in std::iter::once(ring).chain(mate).zip(&ends) {
            let turn = self.laps(wire, k, period)?.unwrap_or(0.) * period;
            let coedges = &mut self.loops[wire].coedges;
            let moved = coedges.len() - end.coedge;
            coedges.rotate_left(end.coedge);
            coedges[moved..].iter_mut().for_each(|c| shift(c, k, turn));
            let start = if turn > 0. { cut.seam } else { cut.seam + period };
            let by = ((start - parameter_edges::uv(&self.loops[wire].coedges[0], false)?[k]) / period).round() * period;
            let coedges = &mut self.loops[wire].coedges;
            coedges.iter_mut().for_each(|c| shift(c, k, by));
            coedges[0].pcurve.control_points[0][k] = start;
            let last = coedges.len() - 1;
            if let Some(p) = coedges[last].pcurve.control_points.last_mut() {
                p[k] = start + turn;
            }
        }
        for wire in self.wires(face).into_iter().filter(|w| *w != ring && Some(*w) != mate) {
            let at = parameter_edges::uv(&self.loops[wire].coedges[0], false)?[k];
            let laps = ((cut.seam - at) / period).ceil() * period;
            self.loops[wire].coedges.iter_mut().for_each(|c| shift(c, k, laps));
        }
        self.start_at(face, k, cut.seam)?;

        let (start, stop) = if turn > 0. { (low, high) } else { (high, low) };
        let first = |builder: &Self, wire: usize| {
            let c = &builder.loops[wire].coedges[0];
            builder.edges[c.edge].vertices[usize::from(c.reversed)]
        };
        let from = first(self, ring);
        let (to, along) = match (mate, pole) {
            (Some(mate), _) => (first(self, mate), ends[1].along),
            (None, Some((row, along))) => {
                let s = &mut self.faces[face].surface;
                let tip = if k == 0 { s.control_points[0][row].clone() } else { s.control_points[row][0].clone() };
                if k == 0 {
                    s.control_points.iter_mut().for_each(|line| line[row].clone_from(&tip));
                } else {
                    s.control_points[row].iter_mut().for_each(|p| p.clone_from(&tip));
                }
                self.vertices.push(Vertex { point: [tip[0], tip[1], tip[2]] });
                (self.vertices.len() - 1, along)
            }
            (None, None) => return Ok(()),
        };
        let away = ends[0].along;
        let forward = away < along;
        let mut line = first_line(&self.faces[face].surface, k, [away.min(along), away.max(along)])?;
        let vertices = if forward { [from, to] } else { [to, from] };
        let last = line.control_points.len() - 1;
        line.control_points[0] = self.vertices[vertices[0]].point.to_vec();
        line.control_points[last] = self.vertices[vertices[1]].point.to_vec();
        let edge = self.edges.len();
        self.edges.push(Edge { degenerate: false, vertices, curve: line });
        self.rebuilt_trims.insert(edge);
        let side = |across: f64, a: f64, b: f64| {
            Curve::from_polyline(vec![point(k, across, a).to_vec(), point(k, across, b).to_vec()])
        };
        let mut coedges = std::mem::take(&mut self.loops[ring].coedges);
        coedges.push(Coedge::new(edge, !forward, side(stop, away, along)?));
        match mate {
            Some(mate) => coedges.append(&mut self.loops[mate].coedges),
            None => coedges.push(self.pole_use(to, point(k, stop, along), point(k, start, along))?),
        }
        coedges.push(Coedge::new(edge, forward, side(start, along, away)?));
        // Shifts and splits round the ends of the rings; the corners are exact.
        let count = coedges.len();
        for i in 0..count {
            let next = coedges[(i + 1) % count].pcurve.control_points[0].clone();
            let straight = coedges[i].edge == edge || self.edges[coedges[i].edge].degenerate;
            let end = coedges[i].pcurve.control_points.len() - 1;
            if straight {
                let own = coedges[i].pcurve.control_points[end].clone();
                coedges[(i + 1) % count].pcurve.control_points[0] = own;
            } else {
                coedges[i].pcurve.control_points[end] = next;
            }
        }
        self.loops[ring].coedges = coedges;
        let face_ = &mut self.faces[face];
        face_.holes.retain(|w| *w != ring && Some(*w) != mate);
        if face_.outer != ring {
            if Some(face_.outer) != mate {
                face_.holes.push(face_.outer);
            }
            face_.outer = ring;
        }
        self.trim_repairs.push(crate::TrimRepair {
            entity: self.face_entity[face],
            curve: None,
            action: if mate.is_some() { "bandSeam" } else { "capPole" },
            chart_origin: None,
            agreement_cells: 0,
        });
        Ok(())
    }

    /// Cut an edge in all its faces where one loop crosses the new seam.
    fn split_edge(&mut self, wire: usize, crossing: Crossing) -> Result<()> {
        let c = &self.loops[wire].coedges[crossing.coedge];
        let (edge, share) = (c.edge, if c.reversed { 1. - crossing.at } else { crossing.at });
        let whole = &self.edges[edge];
        if whole.degenerate {
            return Err(refuse("STEP seam meets a pole"));
        }
        let [a, b] = whole.curve.domain();
        let [head, tail] = whole.curve.split(a + (b - a) * share)?;
        let middle = self.vertices.len();
        let joint = &tail.control_points[0];
        self.vertices.push(Vertex { point: [joint[0], joint[1], joint[2]] });
        let ends = whole.vertices;
        let second = self.edges.len();
        self.edges[edge] = Edge { degenerate: false, vertices: [ends[0], middle], curve: head };
        self.edges.push(Edge { degenerate: false, vertices: [middle, ends[1]], curve: tail });
        if self.rebuilt_trims.contains(&edge) {
            self.rebuilt_trims.insert(second);
        }
        for ring in &mut self.loops {
            let mut i = 0;
            while i < ring.coedges.len() {
                if ring.coedges[i].edge == edge {
                    let reversed = ring.coedges[i].reversed;
                    let [a, b] = ring.coedges[i].pcurve.domain();
                    let at = if reversed { 1. - share } else { share };
                    let [one, two] = ring.coedges[i].pcurve.split(a + (b - a) * at)?;
                    let order = if reversed { [second, edge] } else { [edge, second] };
                    ring.coedges[i] = Coedge::new(order[0], reversed, one);
                    ring.coedges.insert(i + 1, Coedge::new(order[1], reversed, two));
                    i += 1;
                }
                i += 1;
            }
        }
        Ok(())
    }

    fn drop_unused_loops(&mut self) {
        let used = self.faces.iter().flat_map(|f| std::iter::once(f.outer).chain(f.holes.iter().copied()));
        let used = used.collect::<BTreeSet<_>>();
        if used.len() == self.loops.len() {
            return;
        }
        let mut place = vec![usize::MAX; self.loops.len()];
        let mut kept = Vec::new();
        for (i, (ring, entity)) in std::mem::take(&mut self.loops).into_iter().zip(&self.loop_entity).enumerate() {
            if used.contains(&i) {
                place[i] = kept.len();
                self.loops.push(ring);
                kept.push(*entity);
            }
        }
        self.loop_entity = kept;
        for face in &mut self.faces {
            face.outer = place[face.outer];
            face.holes.iter_mut().for_each(|w| *w = place[*w]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_starts_elsewhere_on_the_same_cylinder() {
        let text = "#1=CARTESIAN_POINT('',(0.,0.,0.));#2=DIRECTION('',(0.,0.,1.));#3=DIRECTION('',(1.,0.,0.));\
                    #4=AXIS2_PLACEMENT_3D('',#1,#2,#3);#5=TOROIDAL_SURFACE('',#4,9.,2.);";
        let entities = crate::step_part21::parse_data(text).unwrap();
        let (kind, args) = call(&entities, 5).unwrap();
        let torus = analytic_surface(&entities, kind, args, 1.).unwrap();
        for k in 0..2 {
            for start in [0.4, std::f64::consts::PI, 5.9] {
                let turned = reseam(&torus, k, start).unwrap();
                turned.validate().unwrap();
                assert_eq!(domain(&turned, k), domain(&torus, k));
                for x in [0., 0.3, 2.5, 6.] {
                    let [a, b] = [point(k, x, 1.), point(k, (x + start) % std::f64::consts::TAU, 1.)];
                    let p = turned.evaluate(a[0], a[1]).unwrap().point;
                    let q = torus.evaluate(b[0], b[1]).unwrap().point;
                    assert!(distance(&p, &q) < 1e-9, "axis {k}, start {start}: {p:?} {q:?}");
                }
            }
        }
    }
}
