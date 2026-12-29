//! Share each vertex and edge by a combinatorial index established during the
//! disk arrangement. Two close but distinct crossings can never be welded by
//! a spatial tolerance during assembly.
use super::*;
type Key = (usize, usize);

pub(super) struct Boundary<'a> {
    net: &'a CircularPartition,
    z: &'a [f64],
    tol: f64,
    nodes: BTreeMap<Key, usize>,
    arcs: BTreeMap<Key, usize>,
    lines: BTreeMap<Key, usize>,
    vertices: Vec<Vertex>,
    edges: Vec<Edge>,
    loops: Vec<Loop>,
    faces: Vec<Face>,
    uses: Vec<FaceUse>,
}

impl<'a> Boundary<'a> {
    pub(super) fn new(net: &'a CircularPartition, z: &'a [f64], tol: f64) -> Self {
        Self {
            net,
            z,
            tol,
            nodes: BTreeMap::new(),
            arcs: BTreeMap::new(),
            lines: BTreeMap::new(),
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            uses: vec![],
        }
    }

    fn vertex(&mut self, node: usize, level: usize) -> usize {
        *self.nodes.entry((node, level)).or_insert_with(|| {
            let [x, y] = self.net.nodes[node];
            let id = self.vertices.len();
            self.vertices.push(Vertex {
                point: [x, y, self.z[level]],
            });
            id
        })
    }

    fn arc(&mut self, span: usize, k: usize) -> Result<usize> {
        if let Some(&id) = self.arcs.get(&(span, k)) {
            return Ok(id);
        }
        let s = self.net.spans[span];
        let vertices = s.ends.map(|n| self.vertex(n, k));
        let mut curve = arc_curve(s.arc, self.z[k]);
        for (slot, &v) in [0, 2].into_iter().zip(&vertices) {
            let p = self.vertices[v].point;
            let q = &mut curve.control_points[slot];
            if (p[0] - q[0]).hypot(p[1] - q[1]) > self.tol * 0.125 {
                return Err(refuse(
                    "A shared arc endpoint exceeds the circular fit allowance",
                ));
            }
            q.copy_from_slice(&p);
        }
        let id = self.edges.len();
        self.edges.push(Edge {
            vertices,
            curve,
            degenerate: false,
        });
        self.arcs.insert((span, k), id);
        Ok(id)
    }

    fn vertical(&mut self, node: usize, k: usize) -> usize {
        if let Some(&id) = self.lines.get(&(node, k)) {
            return id;
        }
        let vertices = [self.vertex(node, k), self.vertex(node, k + 1)];
        let [p, q] = vertices.map(|i| self.vertices[i].point.to_vec());
        let id = self.edges.len();
        self.edges.push(Edge {
            vertices,
            curve: crate::line(p, q),
            degenerate: false,
        });
        self.lines.insert((node, k), id);
        id
    }

    fn face(&mut self, surface: Surface, outer: usize, reversed: bool) {
        let holes = (outer + 1..self.loops.len()).collect();
        self.uses.push(FaceUse {
            face: self.faces.len(),
            reversed,
        });
        self.faces.push(Face {
            surface,
            outer,
            holes,
        });
    }

    pub(super) fn wall(&mut self, i: usize, k: usize, reverse: bool) -> Result<()> {
        let [a, b] = self.net.spans[i].ends;
        let low = self.arc(i, k)?;
        let high = self.arc(i, k + 1)?;
        let start = self.vertical(a, k);
        let end = self.vertical(b, k);
        let outer = self.loops.len();
        self.loops.push(Loop {
            coedges: vec![
                Coedge::new(low, false, crate::line(vec![0., 0.], vec![1., 0.])),
                Coedge::new(end, false, crate::line(vec![1., 0.], vec![1., 1.])),
                Coedge::new(high, true, crate::line(vec![1., 1.], vec![0., 1.])),
                Coedge::new(start, true, crate::line(vec![0., 1.], vec![0., 0.])),
            ],
        });
        let c = &self.edges[low].curve;
        let d = &self.edges[high].curve;
        let surface = Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: c.knots.clone(),
            knots_v: vec![0., 0., 1., 1.],
            control_points: c
                .control_points
                .iter()
                .zip(&d.control_points)
                .map(|(p, q)| vec![p.clone(), q.clone()])
                .collect(),
            weights: c.weights.iter().map(|&w| vec![w, w]).collect(),
            periodic_u: false,
            periodic_v: false,
        };
        self.face(surface, outer, reverse);
        Ok(())
    }

    pub(super) fn cap(
        &mut self,
        k: usize,
        rings: Vec<Vec<(usize, bool)>>,
        down: bool,
    ) -> Result<()> {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for &(span, _) in rings.iter().flatten() {
            let edge = self.arc(span, k)?;
            for p in &self.edges[edge].curve.control_points {
                for i in 0..2 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
        if (0..2).any(|i| max[i] - min[i] <= self.tol) {
            return Err(refuse(
                "A circular cap is narrower than its sewing allowance",
            ));
        }
        let outer = self.loops.len();
        for ring in rings {
            let mut coedges = Vec::with_capacity(ring.len());
            for (span, rev) in ring {
                let edge = self.arc(span, k)?;
                let mut uv = self.edges[edge].curve.clone();
                for p in &mut uv.control_points {
                    p.truncate(2);
                    for i in 0..2 {
                        p[i] = (p[i] - min[i]) / (max[i] - min[i]);
                    }
                }
                if rev {
                    uv = uv.reverse()?;
                }
                coedges.push(Coedge::new(edge, rev, uv));
            }
            self.loops.push(Loop { coedges });
        }
        let row = |x| vec![vec![x, min[1], self.z[k]], vec![x, max[1], self.z[k]]];
        self.face(
            Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: vec![row(min[0]), row(max[0])],
                weights: vec![vec![1.; 2]; 2],
                periodic_u: false,
                periodic_v: false,
            },
            outer,
            down,
        );
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Model> {
        if self.faces.is_empty() {
            return Model::empty(self.tol);
        }
        let shells = assemble_imprint_components(
            self.vertices,
            self.edges,
            self.loops,
            self.faces,
            self.uses,
            self.tol,
            &[],
        )?;
        super::super::spatial_relation::with_cavities(shells, &[])
    }
}
