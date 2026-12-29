//! Points where the boundaries of two solids come together: an edge through a
//! face, an edge across an edge, a corner on a face, an edge or a corner. Each
//! one is stored once with its place on both solids, and the directions in
//! which sections leave it follow from the corners of the faces around it.
use super::contacts::{contacts, heading, nearest};
use super::patches::Uv;
use super::symmetry::frame;
use super::*;

mod leaving;

/// Smallest angle between a section and an edge of its face.
const BESIDE: f64 = 1e-4;
/// Faces closer to tangent than this have no section of their own at a node.
const TANGENT: f64 = 1e-5;
/// Faces that bend apart both ways at a node by less than this share do not cross there.
const SADDLE: f64 = 1e-3;
const SAMPLES: usize = 16;
/// Where a section that starts along an edge is looked at, in sizes of the smaller face.
const STEPS: [f64; 4] = [1e-3, 4e-3, 1.6e-2, 6.4e-2];

/// Place of a node on one solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum On {
    Face(usize, Uv),
    Edge(usize, f64),
    Vertex(usize),
}

impl On {
    fn rank(self) -> u8 {
        match self {
            Self::Face(..) => 0,
            Self::Edge(..) => 1,
            Self::Vertex(_) => 2,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub(super) point: V3,
    pub(super) on: [On; 2],
}

/// The part of a face next to a node.
#[derive(Clone, Copy, Debug)]
pub(super) struct Corner {
    pub(super) face: usize,
    pub(super) uv: Uv,
    /// From the first direction to the second, counterclockwise around the
    /// normal of the surface; none inside the face.
    sector: Option<[V3; 2]>,
}

/// Everything two boundaries have in common before their sections are traced.
#[derive(Default)]
pub(super) struct Contacts {
    pub(super) nodes: Vec<Node>,
    /// Solid and edge, with a face of the other solid whose carrier holds it.
    pub(super) lying: BTreeSet<(usize, usize, usize)>,
    /// Pairs of faces on one carrier, and whether both look the same way.
    pub(super) shared: BTreeMap<[usize; 2], bool>,
}

/// A point and the outward normal of a plane face.
pub(super) fn plane_at(site: &Site) -> Result<(V3, V3)> {
    let uv = site.patches[0].middle();
    Ok((site.carrier.point(uv)?, site.outward(uv)?))
}

/// The point of a carrier under a point and its distance, from the last known
/// place or else from the nearest seed; none beyond the end of the carrier.
fn under(
    site: &Site,
    p: V3,
    last: Option<Uv>,
    snap: f64,
    guard: &mut BudgetGuard,
) -> Result<Option<(Uv, f64)>> {
    let from = |start: Uv| -> Result<Option<(Uv, f64)>> {
        let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], start) else {
            return Ok(None);
        };
        Ok(Some((uv, dist(site.carrier.point(uv)?, p))))
    };
    if let Some(start) = last
        && let Some(found) = from(start)?.filter(|f| f.1 <= snap)
    {
        return Ok(Some(found));
    }
    for _ in 0..site.patches.len() / 64 {
        guard.tick()?;
    }
    from(site.near(p)?)
}

/// Points of a piece inside the box of another face. A short overlap falls
/// between the points of the whole piece, so the piece is halved towards it.
fn overlap(own: &Site, patch: &Patch, other: &Site, near: f64) -> Result<Vec<Uv>> {
    let mut open = std::collections::VecDeque::from([patch.clone()]);
    for _ in 0..64 {
        let Some(patch) = open.pop_front() else { break };
        let mut out = Vec::new();
        for uv in patch.grid(patch.poles().map(|n| n + 1)) {
            let p = own.carrier.point(uv)?;
            if other.meets(p, p, near) {
                out.push(uv);
            }
        }
        if out.len() > 3 {
            return Ok(out);
        }
        open.extend(patch.split().into_iter().filter(|p| {
            let [low, high] = p.bounds();
            other.meets(low, high, near)
        }));
    }
    Ok(Vec::new())
}

/// Points of an edge inside the box of a face, the middle first: most edges
/// leave the carrier there. A short stretch falls between the points of the
/// whole edge, so the edge is halved towards the box.
fn inside(curve: &Curve, site: &Site, snap: f64) -> Result<Vec<V3>> {
    let [a, b] = curve.domain();
    let mut out = Vec::new();
    for i in 0..=SAMPLES {
        let i = (i + SAMPLES / 2) % (SAMPLES + 1);
        let p = piece_of(curve, a + (b - a) * i as f64 / SAMPLES as f64)?;
        if site.meets(p, p, snap) {
            out.push(p);
        }
    }
    let mut open = std::collections::VecDeque::from(patches::arcs(curve, [a, b])?);
    for _ in 0..64 {
        let Some(arc) = open.pop_front().filter(|_| out.len() < 3) else {
            break;
        };
        for half in arc.split() {
            let [low, high] = around(&half.hull);
            // Next to a corner on the face everything is close to it.
            if half.size() < 1e4 * snap || !site.meets(low, high, snap) {
                continue;
            }
            let [a, b] = half.range;
            let mut near = Vec::new();
            for i in 0..=4 {
                let p = piece_of(curve, a + (b - a) * f64::from(i) / 4.)?;
                if site.meets(p, p, snap) {
                    near.push(p);
                }
            }
            if near.len() > out.len() {
                out = near;
            }
            open.push_back(half);
        }
    }
    Ok(out)
}

pub(super) fn boundary(model: &Model, face: usize) -> impl Iterator<Item = &Coedge> {
    let face = &model.faces[face];
    (std::iter::once(&face.outer).chain(&face.holes)).flat_map(|w| &model.loops[*w].coedges)
}

/// Sections that leave nodes, by pairs of faces.
pub(super) type Leaving = BTreeMap<[usize; 2], Vec<End>>;
/// Points where pairs of faces have one tangent plane.
pub(super) type Touches = BTreeMap<[usize; 2], Vec<V3>>;

impl Work<'_> {
    /// Whether a whole edge stays on the carrier of a face of the other solid.
    fn lies(
        &self,
        [side, edge, face]: [usize; 3],
        shared: &BTreeMap<[usize; 2], bool>,
    ) -> Result<bool> {
        let curve = &self.models[side].edges[edge].curve;
        let site = &self.sites[1 - side][face];
        // A plane has no ends: an edge may leave its patch on both sides.
        if site.carrier.is_plane() {
            let uv = site.patches[0].middle();
            let (o, n) = (site.carrier.point(uv)?, site.outward(uv)?);
            let height = |p: &Vec<f64>| dot(n, sub([p[0], p[1], p[2]], o)).abs();
            return Ok(curve.control_points.iter().all(|p| height(p) <= self.snap));
        }
        let mut uv = None;
        let inside = inside(curve, site, self.snap)?;
        if inside.is_empty() {
            return Ok(false);
        }
        // An edge lies on the carriers of its own faces, as near as it was made.
        let pair = |own: usize| if side == 0 { [own, face] } else { [face, own] };
        if (self.uses[side][edge].iter()).any(|(own, _)| shared.contains_key(&pair(*own))) {
            return Ok(true);
        }
        if let Some(figure) = self.figure(1 - side, face)? {
            if figure.carries(curve, self.snap)? {
                return Ok(true);
            }
            // A larger face on the same carrier knows the figure better.
            for pair in shared.keys().filter(|pair| pair[1 - side] == face) {
                if let Some(figure) = self.figure(side, pair[side])?
                    && figure.carries(curve, self.snap)?
                {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        for &p in &inside {
            let start = match uv {
                Some(uv) => uv,
                None => site.near(p)?,
            };
            let Ok([foot, _]) = site.carrier.foot(p, [0.; 3], start) else {
                return Ok(false);
            };
            if dist(site.carrier.point(foot)?, p) > self.snap {
                return Ok(false);
            }
            uv = Some(foot);
        }
        Ok(inside.len() > 2)
    }

    pub(super) fn figure(&self, side: usize, face: usize) -> Result<Option<figures::Figure>> {
        let surface = &self.models[side].faces[face].surface;
        self.sites[side][face].figure(surface, self.snap)
    }

    /// Whether two faces lie on one carrier where their boxes meet. A common
    /// point or a common tangent plane is not enough: a grid as dense as the
    /// poles of every piece has to lie on the other carrier.
    fn carrier_shared(&self, [f, g]: [usize; 2], guard: &mut BudgetGuard) -> Result<Option<bool>> {
        let both = [&self.sites[0][f], &self.sites[1][g]];
        if both.iter().all(|s| s.carrier.is_plane()) {
            let [(p, n), (q, m)] = [plane_at(both[0])?, plane_at(both[1])?];
            let size = both[0].size().max(both[1].size());
            let one = norm(cross(n, m)) * size <= self.snap && dot(n, sub(q, p)).abs() <= self.snap;
            return Ok(one.then(|| dot(n, m) > 0.));
        }
        if let (Some(one), Some(two)) = (self.figure(0, f)?, self.figure(1, g)?) {
            let surfaces = [
                &self.models[0].faces[f].surface,
                &self.models[1].faces[g].surface,
            ];
            let size = both[0].size().max(both[1].size());
            if let Some(same) = one.shared(&two, surfaces, size, self.snap)? {
                return Ok(Some(same));
            }
            let (large, k) = if both[0].size() < both[1].size() {
                (two, 0)
            } else {
                (one, 1)
            };
            return large.takes(both[k], surfaces[k], size, self.snap);
        }
        let mut same = None;
        let mut agreed = 0;
        for (own, other) in [(both[0], both[1]), (both[1], both[0])] {
            let mut foot = None;
            for (i, patch) in own.patches.iter().enumerate() {
                let [low, high] = own.bounds[i];
                if !other.meets(low, high, self.near) {
                    continue;
                }
                let common = overlap(own, patch, other, self.near)?;
                for &uv in &common {
                    guard.tick()?;
                    let p = own.carrier.point(uv)?;
                    let Some((at, far)) = under(other, p, foot, self.snap, guard)? else {
                        // Beyond the end of the other carrier.
                        continue;
                    };
                    if far > self.snap {
                        return Ok(None);
                    }
                    foot = Some(at);
                    let turn = dot(own.outward(uv)?, other.outward(at)?);
                    if turn.abs() < 1. - 1e-6 || same.is_some_and(|s| s != (turn > 0.)) {
                        return Ok(None);
                    }
                    same = Some(turn > 0.);
                    agreed += 1;
                }
                // A piece that agrees only next to the other box may leave the
                // carrier over the other face.
                let Some(start) = foot.filter(|_| !common.is_empty()) else {
                    continue;
                };
                for uv in patch.grid(patch.poles().map(|n| n + 1)) {
                    guard.tick()?;
                    let p = own.carrier.point(uv)?;
                    if other.meets(p, p, self.near) {
                        continue;
                    }
                    if let Ok([at, _]) = other.carrier.foot(p, [0.; 3], start)
                        && dist(other.carrier.point(at)?, p) > self.snap
                        && other.holds(at)? == Some(true)
                        && own.holds(uv)? != Some(false)
                    {
                        return Ok(None);
                    }
                }
            }
        }
        Ok(same.filter(|_| agreed > 3))
    }

    /// The place of a point on a face: the face, one of its edges or corners.
    pub(super) fn place_on(&self, side: usize, face: usize, uv: Uv, p: V3) -> Result<Option<On>> {
        let model = self.models[side];
        let mut on = None;
        for c in boundary(model, face) {
            let edge = &model.edges[c.edge];
            for v in edge.vertices {
                if dist(model.vertices[v].point, p) <= self.snap {
                    return Ok(Some(On::Vertex(v)));
                }
            }
            if on.is_none() && !edge.degenerate && self.beside(edge, p) {
                let (t, far) = nearest(&edge.curve, p)?;
                if far <= self.snap {
                    on = Some(On::Edge(c.edge, t));
                }
            }
        }
        if on.is_some() {
            return Ok(on);
        }
        match self.sites[side][face].holds(uv)? {
            Some(true) => Ok(Some(On::Face(face, uv))),
            Some(false) => Ok(None),
            None => Err(unsupported(
                "A point next to the edge of a face is not decided",
            )),
        }
    }

    fn beside(&self, edge: &crate::Edge, p: V3) -> bool {
        let all = &edge.curve.control_points;
        (0..3).all(|k| {
            let low = all.iter().fold(f64::INFINITY, |m, q| m.min(q[k]));
            let high = all.iter().fold(f64::NEG_INFINITY, |m, q| m.max(q[k]));
            low - self.snap <= p[k] && p[k] <= high + self.snap
        })
    }

    fn add_node(
        &self,
        nodes: &mut Vec<Node>,
        point: V3,
        side: usize,
        own: On,
        other: On,
    ) -> Result<()> {
        let on = if side == 0 {
            [own, other]
        } else {
            [other, own]
        };
        for node in nodes.iter_mut() {
            if dist(node.point, point) > 2. * self.snap {
                continue;
            }
            for k in 0..2 {
                let (a, b) = (node.on[k], on[k]);
                match (a, b) {
                    (On::Vertex(i), On::Vertex(j)) if i != j => {
                        return Err(unsupported(
                            "Two corners of a solid are one point of the other",
                        ));
                    }
                    (On::Edge(i, _), On::Edge(j, _)) if i != j => {
                        return Err(unsupported("Two edges come too close to a contact"));
                    }
                    _ if b.rank() > a.rank() => {
                        node.on[k] = b;
                        node.point = point;
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        nodes.push(Node { point, on });
        Ok(())
    }

    /// All nodes, edges on carriers and shared carriers of the two solids.
    pub(super) fn contacts(&self, guard: &mut BudgetGuard) -> Result<Contacts> {
        let mut out = Contacts::default();
        for (f, first) in self.sites[0].iter().enumerate() {
            for (g, second) in self.sites[1].iter().enumerate() {
                guard.tick()?;
                if first.meets(second.low, second.high, self.snap)
                    && let Some(same) = self.carrier_shared([f, g], guard)?
                {
                    out.shared.insert([f, g], same);
                }
            }
        }
        for side in 0..2 {
            let (model, others) = (self.models[side], &self.sites[1 - side]);
            // Corners first; then an edge has nothing to find at its ends.
            let mut touched = BTreeSet::new();
            // A single face may stand here for its solid.
            let mut used = vec![false; model.vertices.len()];
            for (edge, uses) in model.edges.iter().zip(&self.uses[side]) {
                for v in edge.vertices {
                    used[v] |= !uses.is_empty();
                }
            }
            for (v, vertex) in model.vertices.iter().enumerate() {
                if !used[v] {
                    continue;
                }
                let p = vertex.point;
                for (g, site) in others.iter().enumerate() {
                    guard.tick()?;
                    if !site.meets(p, p, self.snap) {
                        continue;
                    }
                    let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], site.near(p)?) else {
                        continue;
                    };
                    if dist(site.carrier.point(uv)?, p) > self.snap {
                        continue;
                    }
                    touched.insert((v, g));
                    if let Some(on) = self.place_on(1 - side, g, uv, p)? {
                        self.add_node(&mut out.nodes, p, side, On::Vertex(v), on)?;
                    }
                }
            }
            for (e, edge) in model.edges.iter().enumerate() {
                if edge.degenerate || self.uses[side][e].is_empty() {
                    continue;
                }
                for (g, site) in others.iter().enumerate() {
                    guard.tick()?;
                    let (low, high) = reach(&edge.curve);
                    if !site.meets(low, high, self.snap) {
                        continue;
                    }
                    if self.lies([side, e, g], &out.shared)? {
                        out.lying.insert((side, e, g));
                        self.along(side, e, g, &mut out.nodes, guard)?;
                        continue;
                    }
                    let ends = edge.vertices.map(|v| touched.contains(&(v, g)));
                    self.through(side, e, g, ends, &mut out.nodes, guard)?;
                }
            }
        }
        Ok(out)
    }

    /// Nodes of an edge on the carrier of a face with the edges of that face.
    fn along(
        &self,
        side: usize,
        e: usize,
        g: usize,
        nodes: &mut Vec<Node>,
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let (model, other) = (self.models[side], self.models[1 - side]);
        for (t, c, s) in self.meetings(side, e, g, guard)? {
            let p = piece_of(&model.edges[e].curve, t)?;
            let own = self.on_edge(model, e, t, p);
            let theirs = self.on_edge(other, c, s, p);
            self.add_node(nodes, p, side, own, theirs)?;
        }
        Ok(())
    }

    /// Where an edge meets the edges of a face of the other solid: its parameter, the
    /// other edge and the parameter there.
    fn meetings(
        &self,
        side: usize,
        e: usize,
        g: usize,
        guard: &mut BudgetGuard,
    ) -> Result<Vec<(f64, usize, f64)>> {
        let (model, other) = (self.models[side], self.models[1 - side]);
        let curve = &model.edges[e].curve;
        let (low, high) = reach(curve);
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for c in boundary(other, g) {
            let edge = &other.edges[c.edge];
            let (from, to) = reach(&edge.curve);
            let apart = (0..3).any(|k| from[k] > high[k] + self.snap || low[k] > to[k] + self.snap);
            if edge.degenerate || apart || !seen.insert(c.edge) {
                continue;
            }
            let pair = if side == 0 { [e, c.edge] } else { [c.edge, e] };
            let known = self.met.borrow().get(&pair).cloned();
            let met = match known {
                Some(met) => met,
                None => {
                    let curves = [0, 1].map(|k| &self.models[k].edges[pair[k]].curve);
                    let met = contacts(curves[0], curves[1], self.snap, guard)?;
                    self.met.borrow_mut().insert(pair, met.clone());
                    met
                }
            };
            out.extend(met.iter().map(|at| (at[side], c.edge, at[1 - side])));
        }
        Ok(out)
    }

    fn on_edge(&self, model: &Model, e: usize, t: f64, p: V3) -> On {
        (model.edges[e].vertices.into_iter())
            .find(|&v| dist(model.vertices[v].point, p) <= self.snap)
            .map_or(On::Edge(e, t), On::Vertex)
    }

    /// An edge that turns back beside a node would cross the face there once more, unseen:
    /// its direction at the node then says the opposite of where it goes. So does an edge
    /// that ends there before it has left the face.
    fn touches_there(&self, curve: &Curve, site: &Site, p: V3) -> Result<()> {
        let t = super::contacts::nearest(curve, p)?.0;
        // None beyond the end of a carrier: there is no face to cross there.
        let height = |t: f64| -> Result<Option<f64>> {
            let p = piece_of(curve, t)?;
            let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], site.near(p)?) else {
                return Ok(None);
            };
            let far = dot(sub(p, site.carrier.point(uv)?), site.outward(uv)?);
            Ok(Some(far))
        };
        let [a, b] = curve.domain();
        let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
        let slope = dot(super::contacts::heading(curve, t)?, site.outward(uv)?);
        for way in [-1., 1.] {
            let room = if way < 0. { t - a } else { b - t };
            let mut step = 1e-4 * (b - a);
            while step < room.min(0.05 * (b - a)) {
                match height(t + way * step)? {
                    Some(far) if far.abs() < 100. * self.near => step *= 2.,
                    Some(_) => break,
                    None => {
                        step *= 0.5;
                        break;
                    }
                }
            }
            if step > room {
                let end = piece_of(curve, if way < 0. { a } else { b })?;
                let Ok([uv, _]) = site.carrier.foot(end, [0.; 3], site.near(end)?) else {
                    continue;
                };
                if dist(end, p) > self.snap
                    && height(t + way * room)?.is_some_and(|far| far.abs() <= self.snap)
                    && site.holds(uv)? == Some(true)
                {
                    return Err(unsupported("An edge touches a face instead of crossing it"));
                }
                continue;
            }
            // The rise is a line and a parabola together; they cancel at the other crossing.
            let Some(rise) = height(t + way * step)? else {
                continue;
            };
            let far = dist(piece_of(curve, t + way * step)?, p);
            let line = way * slope * far;
            if rise.abs() > self.near
                && line * rise < 0.
                && far * line.abs() > self.near * (rise - line).abs()
            {
                return Err(unsupported("An edge touches a face instead of crossing it"));
            }
        }
        Ok(())
    }

    /// Nodes of an edge that passes through the carrier of a face.
    fn through(
        &self,
        side: usize,
        e: usize,
        g: usize,
        touches: [bool; 2],
        nodes: &mut Vec<Node>,
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let curve = &self.models[side].edges[e].curve;
        let site = &self.sites[1 - side][g];
        let mut range = curve.domain();
        let [a, b] = range;
        // The end itself is a node already.
        for k in 0..2 {
            if touches[k] {
                let speed = dist(piece_of(curve, a)?, piece_of(curve, a.midpoint(b))?).max(1e-9);
                let step = (4. * self.snap / speed).min(0.05) * 0.5 * (b - a);
                range[k] += if k == 0 { step } else { -step };
            }
        }
        let height = 100. * self.near;
        let mut found = piercings((curve, range), site, (&[], height), guard);
        if found.is_err() {
            // It may touch the face where it meets the boundary of that face.
            let mut ends = Vec::new();
            for (s, c, r) in self.meetings(side, e, g, guard)? {
                let p = piece_of(curve, s)?;
                let own = self.on_edge(self.models[side], e, s, p);
                let theirs = self.on_edge(self.models[1 - side], c, r, p);
                ends.push((p, own, theirs));
            }
            for (t, uv) in self.grazes(curve, site)? {
                let p = piece_of(curve, t)?;
                let known = ends.iter().any(|x| dist(x.0, p) <= 2. * self.near);
                if !known && let Some(on) = self.place_on(1 - side, g, uv, p)? {
                    ends.push((p, self.on_edge(self.models[side], e, t, p), on));
                }
            }
            let tips = self.models[side].edges[e].vertices;
            let at: Vec<V3> = (ends.iter().map(|x| x.0))
                .chain(
                    (0..2)
                        .filter(|&k| touches[k])
                        .map(|k| self.models[side].vertices[tips[k]].point),
                )
                .collect();
            if !at.is_empty() {
                found = piercings((curve, range), site, (&at, height), guard);
            }
            if found.is_ok() {
                for (p, ..) in &ends {
                    self.touches_there(curve, site, *p)?;
                }
                for (p, own, theirs) in ends {
                    self.add_node(nodes, p, side, own, theirs)?;
                }
            }
        }
        for (t, uv) in found? {
            let p = piece_of(curve, t)?;
            let own = self.on_edge(self.models[side], e, t, p);
            if let Some(on) = self.place_on(1 - side, g, uv, p)? {
                self.add_node(nodes, p, side, own, on)?;
            }
        }
        Ok(())
    }

    /// Where an edge comes to a face and turns back.
    fn grazes(&self, curve: &Curve, site: &Site) -> Result<Vec<(f64, Uv)>> {
        const PARTS: usize = 64;
        let [a, b] = curve.domain();
        // Its way along the normal of the carrier under it.
        let climb = |t: f64| -> Option<(f64, f64, Uv)> {
            let p = piece_of(curve, t).ok()?;
            let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p).ok()?).ok()?;
            let n = site.outward(uv).ok()?;
            let far = dist(site.carrier.point(uv).ok()?, p);
            Some((dot(super::contacts::heading(curve, t).ok()?, n), far, uv))
        };
        let mut out = Vec::new();
        let mut last = None;
        for i in 0..=PARTS {
            // Off the middle, where an edge is often even.
            let t = a + (b - a) * ((i as f64 + 0.31) / (PARTS as f64 + 0.62));
            let now = climb(t).map(|x| (t, x.0));
            if let (Some((from, up)), Some((to, down))) = (last, now)
                && up * down < 0.
            {
                let mut range = [from, to];
                for _ in 0..60 {
                    let t = range[0].midpoint(range[1]);
                    let Some((slope, ..)) = climb(t) else { break };
                    range[usize::from(slope * up < 0.)] = t;
                }
                let t = range[0].midpoint(range[1]);
                if let Some((_, far, uv)) = climb(t)
                    && far <= self.snap
                {
                    out.push((t, uv));
                }
            }
            last = now;
        }
        Ok(out)
    }

    /// The parts of the faces of one solid around a node.
    pub(super) fn corners(&self, side: usize, node: &Node) -> Result<Vec<Corner>> {
        let model = self.models[side];
        let going = |c: &Coedge, start: bool| -> Result<V3> {
            let edge = &model.edges[c.edge];
            if edge.degenerate {
                return Err(unsupported("The tip of a surface lies on the other solid"));
            }
            let [a, b] = edge.curve.domain();
            let d = heading(&edge.curve, if start == c.reversed { b } else { a })?;
            Ok(if c.reversed { scale(d, -1.) } else { d })
        };
        match node.on[side] {
            On::Face(face, uv) => Ok(vec![Corner {
                face,
                uv,
                sector: None,
            }]),
            On::Edge(e, t) => (self.uses[side][e].iter())
                .map(|&(face, c)| {
                    let d = heading(&model.edges[e].curve, t)?;
                    let d = if c.reversed { scale(d, -1.) } else { d };
                    Ok(Corner {
                        face,
                        uv: on_use(model, c, t)?.0,
                        sector: Some([d, scale(d, -1.)]),
                    })
                })
                .collect(),
            On::Vertex(v) => {
                let mut out = Vec::new();
                for (face, record) in model.faces.iter().enumerate() {
                    for wire in std::iter::once(&record.outer).chain(&record.holes) {
                        let all = &model.loops[*wire].coedges;
                        for (i, c) in all.iter().enumerate() {
                            let first = usize::from(c.reversed);
                            if model.edges[c.edge].vertices[first] != v {
                                continue;
                            }
                            let before = &all[(i + all.len() - 1) % all.len()];
                            let [a, b] = c.pcurve.domain();
                            let from = c.trim().map_or(a, |trim| trim.pcurve_parameter[0]);
                            let uv = c.pcurve.evaluate(from.clamp(a, b))?.point;
                            out.push(Corner {
                                face,
                                uv: [uv[0], uv[1]],
                                sector: Some([going(c, true)?, scale(going(before, false)?, -1.)]),
                            });
                        }
                    }
                }
                Ok(out)
            }
        }
    }
}

/// The box of the poles of a curve.
pub(super) fn reach(curve: &Curve) -> (V3, V3) {
    let poles: Vec<V3> = (curve.control_points.iter())
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let [low, high] = around(&poles);
    (low, high)
}

/// Corners of the box around some points.
pub(super) fn around<'a>(all: impl IntoIterator<Item = &'a V3>) -> [V3; 2] {
    let mut out = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for p in all {
        for k in 0..3 {
            out[0][k] = out[0][k].min(p[k]);
            out[1][k] = out[1][k].max(p[k]);
        }
    }
    out
}

impl Assembler<'_> {
    /// The vertex of a node, with every edge that it divides.
    pub(super) fn node(&mut self, point: V3, on: [On; 2]) -> VKey {
        let corner = match on {
            [On::Vertex(v), On::Vertex(w)] => {
                self.join_vertices(v, w);
                return VKey::Orig(0, v);
            }
            [On::Vertex(v), _] => Some((0, v)),
            [_, On::Vertex(w)] => Some((1, w)),
            _ => None,
        };
        let id = self.special(point);
        self.specials[id].orig = corner;
        for (side, on) in on.into_iter().enumerate() {
            if let On::Edge(e, t) = on {
                self.attach_edge(id, side, e, t);
            }
        }
        VKey::Special(id)
    }
}
