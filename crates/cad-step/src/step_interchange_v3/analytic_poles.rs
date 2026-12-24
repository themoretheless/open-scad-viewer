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
    fn pole_use(&mut self, vertex: usize, a: [f64; 2], b: [f64; 2]) -> Result<Coedge> {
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
            let work = verify_correspondence(&edge.curve, &c.pcurve, s, c.reversed, true, false)?;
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
        let matches = |p: &[f64]| distance(p, &point) <= 1e-9;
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

    /// Return a common tip only for a topologically shared point whose
    /// whole limiting control row is within the model's rounding allowance.
    pub(super) fn axial_chart(
        &mut self,
        id: usize,
        wire: usize,
        s: &mut Surface,
        carrier: &str,
    ) -> Result<()> {
        let ring = &self.loops[wire].coedges;
        let mut gaps = Vec::new();
        if matches!(carrier, "CONICAL_SURFACE" | "SPHERICAL_SURFACE") && self.allow_degenerate {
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
                    .all(|p| distance(&p[row], &point) <= 1e-9)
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
