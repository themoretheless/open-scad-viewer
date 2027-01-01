//! Charts that close in space at a point need a nonempty UV interval.
//! Do not create STEP entity ids for chart-only vertices or edges.
use super::parameter_edges::uv;
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

/// Keep authored entity order followed by the chart-only topology in
/// traversal order. Only real entity numbers enter the provenance map.
pub(super) fn order<T>(items: &mut Vec<T>, map: &mut BTreeMap<usize, usize>) -> Vec<usize> {
    let mut old = std::mem::take(items)
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    let mut remap = vec![0; old.len()];
    items.reserve(old.len());
    for index in map.values_mut() {
        let at = *index;
        *index = items.len();
        remap[at] = *index;
        items.push(old[at].take().expect("unique STEP entity index"));
    }
    for (i, item) in old.into_iter().enumerate() {
        if let Some(item) = item {
            remap[i] = items.len();
            items.push(item);
        }
    }
    remap
}

fn distance(p: &[f64], q: &[f64]) -> f64 {
    p.iter()
        .zip(q)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}
fn trace(a: [f64; 2], b: [f64; 2]) -> Result<Curve> {
    Curve::from_polyline(vec![a.to_vec(), b.to_vec()])
}
impl DirectBuilder<'_> {
    pub(super) fn pole_use(&mut self, vertex: usize, a: [f64; 2], b: [f64; 2]) -> Result<Coedge> {
        let edge = self.edges.len();
        let p = self.vertices[vertex].point.to_vec();
        self.edges.push(Edge {
            degenerate: true,
            vertices: [vertex, vertex],
            curve: Curve::from_polyline(vec![p.clone(), p])?,
        });
        Ok(Coedge::new(edge, false, trace(a, b)?))
    }

    fn record_chart(
        &mut self,
        id: usize,
        action: &'static str,
        wire: usize,
        s: &Surface,
    ) -> Result<()> {
        let mut cells = 0;
        for c in &self.loops[wire].coedges {
            let edge = &self.edges[c.edge];
            let work = if self.rebuilt_trims.contains(&c.edge) {
                let tolerance = self.tolerance_mm.clamp(1e-10, 1e-2);
                verify_correspondence_within(&edge.curve, &c.pcurve, s, c.reversed, true, false, tolerance)?
            } else {
                let tolerance = self.declared_agreement_mm();
                verify_correspondence_within(&edge.curve, &c.pcurve, s, c.reversed, true, false, tolerance)?
            };
            self.remaining_trim_work = self
                .remaining_trim_work
                .checked_sub(work)
                .ok_or_else(|| refuse("STEP analytic chart exceeded trim proof budget"))?;
            cells += work;
        }
        self.trim_repairs.push(crate::TrimRepair {
            entity: id,
            curve: None,
            action,
            chart_origin: None,
            agreement_cells: cells,
        });
        Ok(())
    }

    /// A sole VERTEX_LOOP at a pole is the conventional whole sphere.
    /// Both collapsed latitude edges are exact control rows. The meridian
    /// is shared by two opposite uses of the very same spatial edge.
    /// The loop of a whole face that is closed both ways, such as a ring, and so has no edge
    /// in the file: once round its chart, along one seam and the other.
    pub(super) fn ring_chart(&mut self, id: usize, loop_id: usize, vertex_id: usize, s: &Surface) -> Result<usize> {
        if self.vertex_map.contains_key(&vertex_id) {
            return Err(refuse("Cannot move a shared VERTEX_LOOP"));
        }
        let vertex = self.vertex(vertex_id)?;
        let corner = &s.control_points[0][0];
        self.vertices[vertex].point = [corner[0], corner[1], corner[2]];
        let along_u = Curve {
            degree: s.degree_u,
            knots: s.knots_u.clone(),
            control_points: s.control_points.iter().map(|row| row[0].clone()).collect(),
            weights: s.weights.iter().map(|row| row[0]).collect(),
            periodic: false,
        };
        let along_v = Curve {
            degree: s.degree_v,
            knots: s.knots_v.clone(),
            control_points: s.control_points[0].clone(),
            weights: s.weights[0].clone(),
            periodic: false,
        };
        let ([u0, u1], [v0, v1]) = (along_u.domain(), along_v.domain());
        let first = self.edges.len();
        for curve in [along_u, along_v] {
            self.edges.push(Edge { degenerate: false, vertices: [vertex, vertex], curve });
        }
        let coedges = vec![
            Coedge::new(first, false, trace([u0, v0], [u1, v0])?),
            Coedge::new(first + 1, false, trace([u1, v0], [u1, v1])?),
            Coedge::new(first, true, trace([u1, v1], [u0, v1])?),
            Coedge::new(first + 1, true, trace([u0, v1], [u0, v0])?),
        ];
        let wire = self.loops.len();
        self.loops.push(Loop { coedges });
        self.loop_entity.push(loop_id);
        self.record_chart(id, "ringVertexLoop", wire, s)?;
        Ok(wire)
    }

    pub(super) fn sphere_chart(
        &mut self,
        id: usize,
        loop_id: usize,
        vertex_id: usize,
        s: &Surface,
    ) -> Result<usize> {
        if !self.allow_degenerate {
            return Err(refuse("Spherical pole charts require STEP /6 or later"));
        }
        let poles = crate::periodic_import::poles::poles(s);
        let [south, north] = poles.as_slice() else {
            return Err(refuse("Expected two collapsed sphere latitudes"));
        };
        let existing = self.vertex_map.contains_key(&vertex_id);
        let supplied = self.vertex(vertex_id)?;
        let point = self.vertices[supplied].point;
        let near = if self.neighbours.is_some() { self.tolerance_mm } else { 1e-9 };
        let matches = |p: &[f64]| distance(p, &point) <= near;
        let other = self.vertices.len();
        let (a, b, opposite) = match (matches(&south.world), matches(&north.world)) {
            (true, false) => (supplied, other, north.world),
            (false, true) => (other, supplied, south.world),
            _ => return Err(refuse("Spherical VERTEX_LOOP is not a unique chart pole")),
        };
        let anchor = if a == supplied {
            south.world
        } else {
            north.world
        };
        if existing && anchor != point {
            return Err(refuse("Cannot move a shared spherical VERTEX_LOOP"));
        }
        self.vertices[supplied].point = anchor;
        self.vertices.push(Vertex { point: opposite });
        let meridian = Curve {
            degree: s.degree_v,
            knots: s.knots_v.clone(),
            control_points: s.control_points[0].clone(),
            weights: s.weights[0].clone(),
            periodic: false,
        };
        let seam = self.edges.len();
        self.edges.push(Edge {
            degenerate: false,
            vertices: [a, b],
            curve: meridian,
        });
        let (sw, se, ne, nw) = (
            [0., -FRAC_PI_2],
            [TAU, -FRAC_PI_2],
            [TAU, FRAC_PI_2],
            [0., FRAC_PI_2],
        );
        let coedges = vec![
            self.pole_use(a, sw, se)?,
            Coedge::new(seam, false, trace(se, ne)?),
            self.pole_use(b, ne, nw)?,
            Coedge::new(seam, true, trace(nw, sw)?),
        ];
        let wire = self.loops.len();
        self.loops.push(Loop { coedges });
        self.loop_entity.push(loop_id);
        self.record_chart(id, "sphereVertexLoop", wire, s)?;
        Ok(wire)
    }

    /// How far the authored vertex may lie from the pole of the surface.
    fn pole_reach(&self, left: &Coedge, right: &Coedge) -> f64 {
        let rebuilt = self.rebuilt_trims.contains(&left.edge) && self.rebuilt_trims.contains(&right.edge);
        if rebuilt && self.interior_point_selectors { self.tolerance_mm.clamp(1e-9, 1e-2) } else { 1e-9 }
    }

    /// Two rebuilt curves that share a vertex at a pole end on the pole itself, not a
    /// projection error away from it. Their longitudes stay as they are.
    fn reach_poles(&mut self, wire: usize, s: &Surface) -> Result<()> {
        let high = s.control_points[0].len() - 1;
        let n = self.loops[wire].coedges.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let (left, right) = (&self.loops[wire].coedges[i], &self.loops[wire].coedges[j]);
            let reach = self.pole_reach(left, right);
            let v = self.edges[left.edge].vertices[usize::from(!left.reversed)];
            if i == j || reach <= 1e-9 || v != self.edges[right.edge].vertices[usize::from(right.reversed)] {
                continue;
            }
            let point = self.vertices[v].point;
            for (row, latitude) in [(0, s.knots_v[s.degree_v]), (high, s.knots_v[high + 1])] {
                if !s.control_points.iter().all(|p| distance(&p[row], &point) <= reach) {
                    continue;
                }
                let ring = &mut self.loops[wire].coedges;
                let last = ring[i].pcurve.control_points.len() - 1;
                ring[i].pcurve.control_points[last][1] = latitude;
                ring[j].pcurve.control_points[0][1] = latitude;
            }
        }
        Ok(())
    }

    /// Return a common tip only for a topologically shared point whose
    /// whole limiting control row is within the model's rounding allowance.
    pub(super) fn axial_chart(
        &mut self,
        id: usize,
        wire: usize,
        s: &mut Surface,
        carrier: &str,
    ) -> Result<()> {
        let polar = matches!(carrier, "CONICAL_SURFACE" | "SPHERICAL_SURFACE") && self.allow_degenerate;
        if polar && self.interior_point_selectors {
            self.reach_poles(wire, s)?;
        }
        if polar && !weld::is_continuous(&self.loops[wire].coedges, s) {
            let ring = &mut self.loops[wire].coedges;
            normalize_u_ranges(ring, s)?;
            align_generators(ring, s)?;
        }
        let ring = &self.loops[wire].coedges;
        let mut gaps = Vec::new();
        if polar {
            let high = s.control_points[0].len() - 1;
            for (i, left) in ring.iter().enumerate() {
                let right = &ring[(i + 1) % ring.len()];
                let a = uv(left, true)?;
                let b = uv(right, false)?;
                if a[1] != b[1]
                    || self.edges[left.edge].degenerate
                    || self.edges[right.edge].degenerate
                {
                    continue;
                }
                let v = self.edges[left.edge].vertices[usize::from(!left.reversed)];
                if v != self.edges[right.edge].vertices[usize::from(right.reversed)] {
                    continue;
                }
                let row = if a[1] == s.knots_v[s.degree_v] {
                    0
                } else if a[1] == s.knots_v[high + 1] {
                    high
                } else {
                    continue;
                };
                let point = self.vertices[v].point;
                if s.control_points
                    .iter()
                    .all(|p| distance(&p[row], &point) <= self.pole_reach(left, right))
                {
                    if gaps.iter().any(|&(_, _, r)| r == row) {
                        return Err(refuse("Multiple unresolved gaps at the same pole"));
                    }
                    gaps.push((i, v, row));
                }
            }
        }
        let tips = gaps.iter().map(|g| g.0).collect::<Vec<_>>();
        let ring = &mut self.loops[wire].coedges;
        parameter_edges::orient_seams(ring, &tips)?;
        let shifted = align_shores(ring, &tips, carrier == "TOROIDAL_SURFACE")?;
        weld_corners(ring);
        let action = if !gaps.is_empty() {
            Some(if carrier == "CONICAL_SURFACE" {
                "coneApex"
            } else {
                "spherePole"
            })
        } else if shifted {
            Some("alignAnalyticSeam")
        } else {
            None
        };
        for (i, v, row) in gaps.into_iter().rev() {
            let ring = &self.loops[wire].coedges;
            let a = uv(&ring[i], true)?;
            let b = uv(&ring[(i + 1) % ring.len()], false)?;
            if a[1] != b[1] || a[0] == b[0] {
                return Err(refuse("Pole has no nonempty latitude interval"));
            }
            for p in &mut s.control_points {
                p[row] = self.vertices[v].point.to_vec();
            }
            let c = self.pole_use(v, a, b)?;
            self.loops[wire].coedges.insert(i + 1, c);
        }
        if let Some(action) = action {
            self.record_chart(id, action, wire, s)?;
        }
        Ok(())
    }
}

/// The length of a generator is rounded in the file, so its trim can stop a few units in the last place away from
/// the latitude that it meets. The end moves onto that constant coordinate, or the chart is no longer a rectangle.
fn weld_corners(ring: &mut [Coedge]) {
    let n = ring.len();
    for i in 0..n {
        let j = (i + 1) % n;
        for k in 0..2 {
            let constant = |c: &Coedge| {
                let x = c.pcurve.control_points[0][k];
                c.pcurve.control_points.iter().all(|p| p[k] == x).then_some(x)
            };
            let (a, b) = (constant(&ring[i]), constant(&ring[j]));
            let near = |x: f64, y: f64| x != y && (x - y).abs() <= 1e-13 * x.abs().max(1.);
            match (a, b) {
                (Some(x), None) => {
                    let end = &mut ring[j].pcurve.control_points[0][k];
                    if near(x, *end) {
                        *end = x;
                    }
                }
                (None, Some(x)) => {
                    let end = ring[i].pcurve.control_points.last_mut().expect("trim curves have control points");
                    if near(x, end[k]) {
                        end[k] = x;
                    }
                }
                _ => {}
            }
        }
    }
}

/// Bring every loop pcurve into the natural U chart range when it is merely
/// a whole-period lift of the same interval. A cone trim can be authored on
/// [2π,3π] while its generator lies at π; folding each edge to the same
/// fundamental sheet lets pole insertion stay inside the closed chart.
fn normalize_u_ranges(ring: &mut [Coedge], s: &Surface) -> Result<bool> {
    let nu = s.control_points.len();
    let lo = s.knots_u[s.degree_u];
    let hi = s.knots_u[nu];
    let period = hi - lo;
    if !(period > 0. && period.is_finite()) {
        return Ok(false);
    }
    let mut changed = false;
    for c in ring.iter_mut() {
        let min = c.pcurve.control_points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let max = c.pcurve.control_points.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        if !min.is_finite() || !max.is_finite() || min >= lo - 1e-9 && max <= hi + 1e-9 {
            continue;
        }
        let mid = (min + max) * 0.5;
        let k = ((mid - (lo + hi) * 0.5) / period).round();
        if k == 0. {
            continue;
        }
        let shift = -k * period;
        for p in &mut c.pcurve.control_points {
            p[0] += shift;
        }
        changed = true;
    }
    // Projection roundoff can leave a boundary vertex a few ulps outside the
    // natural chart. Pole authority compares endpoints exactly, so snap values
    // within numerical noise onto the authored chart shores.
    for c in ring.iter_mut() {
        for p in &mut c.pcurve.control_points {
            if (p[0] - lo).abs() <= 1e-9 {
                p[0] = lo;
            } else if (p[0] - hi).abs() <= 1e-9 {
                p[0] = hi;
            } else if p[0] > lo - 1e-9 && p[0] < lo {
                p[0] = lo;
            } else if p[0] > hi && p[0] < hi + 1e-9 {
                p[0] = hi;
            }
        }
    }
    Ok(changed)
}

/// Shift a constant-u generator or seam edge to the adjacent trimming
/// arc's endpoint representative when they coincide modulo the closed U
/// period. Without this, a pole edge inserted across the gap can take the
/// opposite semicircle and turn the signed UV loop inside out.
fn align_generators(ring: &mut [Coedge], s: &Surface) -> Result<bool> {
    let nu = s.control_points.len();
    let du = [s.knots_u[s.degree_u], s.knots_u[nu]];
    let period = du[1] - du[0];
    if !(period > 0. && period.is_finite()) {
        return Ok(false);
    }
    let n = ring.len();
    let mut shifts = Vec::new();
    for i in 0..n {
        let cp = &ring[i].pcurve.control_points;
        let a = cp[0][0];
        if cp.iter().any(|p| p[0] != a) {
            continue;
        }
        let constant = |j: usize| {
            let other = &ring[j].pcurve.control_points;
            other.iter().all(|p| p[0] == other[0][0])
        };
        let mut target: Option<f64> = None;
        let mut conflict = false;
        for (j, end) in [((i + n - 1) % n, true), ((i + 1) % n, false)] {
            if constant(j) {
                continue;
            }
            let b = uv(&ring[j], end)?[0];
            let diff = b - a;
            if (diff - period * (diff / period).round()).abs() <= 1e-9 {
                match target {
                    Some(previous) if (previous - b).abs() > 1e-9 => conflict = true,
                    _ => target = Some(b),
                }
            }
        }
        if conflict {
            return Err(refuse("Conflicting STEP generator shores at pole"));
        }
        if let Some(t) = target
            && t != a
        {
            shifts.push((i, t));
        }
    }
    for (i, t) in &shifts {
        for p in &mut ring[*i].pcurve.control_points {
            p[0] = *t;
        }
    }
    Ok(!shifts.is_empty())
}

/// An open sector on a reversed cone can use 0 for the generator
/// and 2π for the same endpoint on its trimming arc. Only shift an
/// entire constant coordinate if adjacent varying intervals agree.
fn align_shores(ring: &mut [Coedge], tips: &[usize], double: bool) -> Result<bool> {
    let mut shifted = false;
    let n = ring.len();
    for k in 0..=usize::from(double) {
        for i in 0..n {
            let a = ring[i].pcurve.control_points[0][k];
            if (a != 0. && a != TAU) || !ring[i].pcurve.control_points.iter().all(|p| p[k] == a) {
                continue;
            }
            let prev = (i + n - 1) % n;
            let mut target = None;
            for (j, end, gap) in [(prev, true, prev), ((i + 1) % n, false, i)] {
                if tips.contains(&gap) {
                    continue;
                }
                let b = uv(&ring[j], end)?[k];
                if (b == 0. || b == TAU) && uv(&ring[j], !end)?[k] != b {
                    if target.is_some_and(|t| t != b) {
                        return Err(refuse("Conflicting STEP generator shores"));
                    }
                    target = Some(b);
                }
            }
            if let Some(b) = target
                && a != b
            {
                for p in &mut ring[i].pcurve.control_points {
                    p[k] = b;
                }
                shifted = true;
            }
        }
    }
    Ok(shifted)
}
