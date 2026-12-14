//! Trim the original freeform caps, sew identical full traces, and keep
//! the walls only on the true footprint. A wall can end at a collapsed
//! ruling. A change from two intervals to one needs a split vertical edge.
use super::*;
use crate::{Body, Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex, line, shell_thickness::side};
use nurbs_core::curve::Curve;
use nurbs_intersect::RuledRim;
use std::collections::BTreeMap;

pub(super) struct Builder {
    model: Model,
    uses: Vec<FaceUse>,
    by_vertex: BTreeMap<[u64; 3], usize>,
    by_pair: BTreeMap<[usize; 2], Vec<usize>>,
}

fn reversed(mut c: Curve) -> Curve {
    // All traces are single Bezier curves with clamped unit clocks.
    c.control_points.reverse();
    c.weights.reverse();
    c
}

fn endpoint(c: &Curve, end: bool) -> Vec<f64> {
    c.control_points[if end { c.degree } else { 0 }].clone()
}

impl Builder {
    pub fn new(tolerance: f64) -> Result<Self> {
        Ok(Self {
            model: Model::empty(tolerance)?,
            uses: vec![],
            by_vertex: BTreeMap::new(),
            by_pair: BTreeMap::new(),
        })
    }
    fn vertex(&mut self, p: &[f64]) -> Result<usize> {
        let point = [p[0], p[1], p[2]];
        let key = point.map(|v| if v == 0. { 0 } else { v.to_bits() });
        if let Some(&i) = self.by_vertex.get(&key) {
            return Ok(i);
        }
        if self
            .model
            .vertices
            .iter()
            .any(|v| (0..3).all(|i| (point[i] - v.point[i]).abs() <= self.model.tolerance_mm))
        {
            return Err(refuse(
                "Distinct partition vertices are not separated at model tolerance",
            ));
        }
        let i = self.model.vertices.len();
        self.model.vertices.push(Vertex { point });
        self.by_vertex.insert(key, i);
        Ok(i)
    }
    fn edge(&mut self, c: Curve, uv: Curve) -> Result<Coedge> {
        let vertices = [
            self.vertex(&c.control_points[0])?,
            self.vertex(&c.control_points[c.degree])?,
        ];
        let [u, v] = vertices;
        let key = [u.min(v), u.max(v)];
        if u == v {
            if !c.control_points.iter().all(|p| *p == c.control_points[0]) {
                return Err(refuse("Unresolved nonconstant trace with coincident ends"));
            }
        } else if let Some(candidates) = self.by_pair.get(&key) {
            for &idx in candidates {
                let other = &self.model.edges[idx];
                let rev = other.vertices != vertices;
                let same = if rev {
                    reversed(c.clone()) == other.curve
                } else {
                    c == other.curve
                };
                if same {
                    return Ok(Coedge::new(idx, rev, uv));
                }
            }
        }
        let index = self.model.edges.len();
        if u != v {
            self.by_pair.entry(key).or_default().push(index);
        }
        self.model.edges.push(Edge {
            curve: c,
            vertices,
            degenerate: u == v,
        });
        Ok(Coedge::new(index, false, uv))
    }
    fn face(&mut self, surface: Surface, coedges: Vec<Coedge>, reversed: bool) {
        let i = self.model.faces.len();
        let outer = self.model.loops.len();
        self.model.loops.push(Loop { coedges });
        self.model.faces.push(Face {
            surface,
            outer,
            holes: vec![],
        });
        self.uses.push(FaceUse { face: i, reversed });
    }
    fn vertical(
        &mut self,
        wire: &mut Vec<Coedge>,
        r: &RuledRim,
        ends: [usize; 2],
        end: bool,
    ) -> Result<()> {
        let point = |k| endpoint(&r.images[k], end);
        let (a, b) = (point(ends[0]), point(ends[1]));
        let s = if end { 1. } else { 0. };
        let mut stations = vec![(a.clone(), 0.)];
        // Split at every intervening level. This keeps the identical
        // segmentation on the two sides of a split, even at a triple point.
        if a != b {
            let mut k = 0;
            for l in 1..3 {
                if (b[l] - a[l]).abs() > (b[k] - a[k]).abs() {
                    k = l;
                }
            }
            for id in 0..r.images.len() {
                let c = point(id);
                let t = (c[k] - a[k]) / (b[k] - a[k]);
                if t > 0. && t < 1. {
                    stations.push((c, t));
                }
            }
            stations.sort_by(|a, b| a.1.total_cmp(&b.1));
            stations.dedup_by(|a, b| a.0 == b.0);
            if stations.windows(2).any(|w| w[0].1 >= w[1].1) {
                return Err(refuse("Unrepresentable vertical split"));
            }
        }
        stations.push((b, 1.));
        if !end {
            stations.reverse();
        }
        for w in stations.windows(2) {
            wire.push(self.edge(
                line(w[0].0.clone(), w[1].0.clone()),
                line(vec![s, w[0].1], vec![s, w[1].1]),
            )?);
        }
        Ok(())
    }
    fn wall(&mut self, r: &RuledRim, ends: [usize; 2], reverse: bool) -> Result<()> {
        let [a, b] = ends.map(|id| &r.images[id]);
        if a == b || a.degree != b.degree || a.weights != b.weights || a.knots != b.knots {
            return Err(refuse("Unproved common wall clock"));
        }
        let uv = |x, y| line(vec![x, y], vec![1. - x, y]);
        let mut uses = vec![self.edge(a.clone(), uv(0., 0.))?];
        self.vertical(&mut uses, r, ends, true)?;
        uses.push(self.edge(reversed(b.clone()), uv(1., 1.))?);
        self.vertical(&mut uses, r, ends, false)?;
        self.face(side(a, b), uses, reverse);
        Ok(())
    }
    // UV loops have to be counterclockwise on the native surface even
    // when the registered chart is mirrored. Face sense then restores
    // the common 3D traversal without changing the carrier.
    fn ring(&mut self, edges: &[RuledRim], id: usize, flip: bool) -> Result<Vec<Coedge>> {
        let mut wire = Vec::with_capacity(edges.len());
        for r in edges {
            let c = r.images[id].clone();
            let uv = r.pcurves[id].clone();
            wire.push(if flip {
                self.edge(reversed(c), reversed(uv))?
            } else {
                self.edge(c, uv)?
            });
        }
        if flip {
            wire.reverse();
        }
        Ok(wire)
    }
    pub fn cap(
        &mut self,
        panel: usize,
        id: usize,
        sheets: &[&Surface],
        p: &RuledPartition,
        reversed: bool,
    ) -> Result<()> {
        let flip = p.maps[id].opposite_normals;
        let wire = self.ring(&p.panels[panel], id, flip)?;
        let index = self.model.faces.len();
        self.face(sheets[id].clone(), wire, reversed ^ flip);
        for hole in &p.holes[panel] {
            let coedges = self.ring(hole, id, flip)?;
            let idx = self.model.loops.len();
            self.model.loops.push(Loop { coedges });
            self.model.faces[index].holes.push(idx);
        }
        Ok(())
    }
    /// Subtract the neighbour's occupied bands in the common edge order.
    /// A shallow pocket leaves only the top part of the wall exposed. When
    /// two levels coincide on the rim, their intervening band disappears.
    fn exposed(
        &mut self,
        rim: &RuledRim,
        ends: [usize; 2],
        neighbour: usize,
        p: &RuledPartition,
        intervals: &[Vec<[usize; 2]>],
        reverse: bool,
    ) -> Result<()> {
        let [mut low, high] = ends.map(|i| rim.ranks[i]);
        let mut bottom = ends[0];
        for range in &intervals[neighbour] {
            let [a, b] = range.map(|k| p.levels[neighbour][k][0]);
            let [s, t] = [a, b].map(|i| rim.ranks[i]);
            if s >= high {
                break;
            }
            if t <= low || s == t {
                continue;
            }
            if s > low {
                self.wall(rim, [bottom, a], reverse)?;
            }
            low = t;
            bottom = b;
            if low >= high {
                return Ok(());
            }
        }
        if low < high {
            self.wall(rim, [bottom, ends[1]], reverse)?;
        }
        Ok(())
    }
    pub fn add(
        &mut self,
        c: Cell,
        sheets: &[&Surface],
        p: &RuledPartition,
        intervals: &[Vec<[usize; 2]>],
    ) -> Result<()> {
        let ends = c.range.map(|r| p.levels[c.side][r][0]);
        let reverse = p.orientation < 0;
        for (i, id) in ends.into_iter().enumerate() {
            self.cap(c.side, id, sheets, p, reverse ^ (i == 0))?;
        }
        for r in p.rims(c.side) {
            match r.adjacent_panel {
                None => self.wall(r, ends, reverse)?,
                Some(j) if p.footprints[c.side] != p.footprints[j] => {
                    self.exposed(r, ends, j, p, intervals, reverse)?
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
    pub fn model(mut self, closed: bool) -> Model {
        self.model.shells.push(Shell {
            faces: self.uses,
            closed,
        });
        if closed {
            self.model.bodies.push(Body {
                outer_shell: 0,
                inner_shells: vec![],
            });
        }
        self.model
    }
}
