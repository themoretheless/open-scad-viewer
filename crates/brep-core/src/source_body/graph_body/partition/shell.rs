//! Material boundary plus ruled outer walls. Use the exact 3D polynomial
//! along a whole oriented edge as its key. Sharing two endpoints does not
//! imply that the edge is the same (e.g. between two parallel cuts).
use super::{Graph, Point, Poly, Polygon, Q, error, pow, q, require};
use crate::{Body, Coedge, Edge, Face, FaceUse, Loop, Model, Result, Shell, Vertex};
use num_traits::{One, Signed, ToPrimitive, Zero};
use nurbs_core::{curve::Curve, surface::Surface};
use std::collections::BTreeMap;
mod conic;
mod overlay;
pub(super) use conic::assemble as assemble_conic;
pub(super) use overlay::sew;

type Pole = [Q; 3];
type Arc = Vec<Pole>;

fn number(i: usize) -> Q {
    Q::from_integer(i.into())
}
fn binomial(n: usize, k: usize) -> usize {
    (0..k).fold(1, |v, i| v * (n - i) / (i + 1))
}

/// Blossom the two affine clocks along a line, then express the resulting
/// polynomial in the common degree-four Bernstein basis. Polynomial degree
/// is at most two independently in each coordinate.
fn heights(z: &Poly, a: &Point, b: &Point) -> [Q; 5] {
    let d = [&b[0] - &a[0], &b[1] - &a[1]];
    let mut c: [Q; 5] = std::array::from_fn(|_| Q::zero());
    for (i, row) in z.iter().enumerate() {
        for (j, x) in row.iter().enumerate() {
            if x.is_zero() {
                continue;
            }
            for r in 0..=i {
                for s in 0..=j {
                    let h = x * number(binomial(i, r) * binomial(j, s));
                    c[r + s] +=
                        h * pow(&a[0], i - r) * pow(&d[0], r) * pow(&a[1], j - s) * pow(&d[1], s);
                }
            }
        }
    }
    std::array::from_fn(|k| {
        (0..=k)
            .map(|i| &c[i] * number(binomial(k, i)) / number(binomial(4, i)))
            .sum()
    })
}

pub(super) struct Builder {
    result: Model,
    range: [[Q; 2]; 2],
    vertices: BTreeMap<Pole, usize>,
    edges: BTreeMap<Arc, usize>,
    uses: Vec<FaceUse>,
    conic_edges: BTreeMap<usize, usize>,
}

fn curve(points: Vec<Vec<f64>>) -> Curve {
    let n = points.len();
    Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: points,
        weights: vec![1.; n],
        periodic: false,
    }
}
fn rim(a: &Point, b: &Point) -> bool {
    (0..2).any(|i| a[i] == b[i] && (a[i].is_zero() || a[i].is_one()))
}
fn reversed(a: &Arc) -> Arc {
    a.iter().rev().cloned().collect()
}

impl Builder {
    pub fn new(xy: [[f64; 2]; 2], tol: f64) -> Result<Self> {
        let range = [[q(xy[0][0])?, q(xy[0][1])?], [q(xy[1][0])?, q(xy[1][1])?]];
        Ok(Self {
            result: Model::empty(tol)?,
            range,
            vertices: BTreeMap::new(),
            edges: BTreeMap::new(),
            uses: vec![],
            conic_edges: BTreeMap::new(),
        })
    }
    fn arc(&self, graph: &Graph<'_>, a: &Point, b: &Point) -> Arc {
        let xyz = |k: usize, i: usize| {
            let t = (&a[k] * number(4 - i) + &b[k] * number(i)) / number(4);
            &self.range[k][0] + (&self.range[k][1] - &self.range[k][0]) * t
        };
        heights(&graph.poly, a, b)
            .into_iter()
            .enumerate()
            .map(|(i, z)| [xyz(0, i), xyz(1, i), z])
            .collect()
    }
    fn point(&self, p: &Pole) -> Result<[f64; 3]> {
        let mut out = [0.; 3];
        let limit = q(self.result.tolerance_mm)? / number(32);
        for (x, y) in out.iter_mut().zip(p) {
            *x = y
                .to_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| error("Unrepresentable graph vertex"))?;
            require(
                (q(*x)? - y).abs() <= limit,
                "Graph rounding exceeds the boundary budget",
            )?;
        }
        Ok(out)
    }
    fn vertex(&mut self, p: &Pole) -> Result<usize> {
        if let Some(&i) = self.vertices.get(p) {
            return Ok(i);
        }
        let point = self.point(p)?;
        require(
            self.result
                .vertices
                .iter()
                .all(|v| (0..3).any(|i| (v.point[i] - point[i]).abs() > self.result.tolerance_mm)),
            "Distinct graph vertices are not separated at model tolerance",
        )?;
        let i = self.vertices.len();
        self.vertices.insert(p.clone(), i);
        self.result.0.vertices.push(Vertex { point });
        Ok(i)
    }
    fn edge(&mut self, points: Arc, a: [f64; 2], b: [f64; 2]) -> Result<Coedge> {
        let pcurve = curve(vec![a.to_vec(), b.to_vec()]);
        let ends = [
            self.vertex(&points[0])?,
            self.vertex(&points[points.len() - 1])?,
        ];
        let collapsed = ends[0] == ends[1];
        if !collapsed {
            if let Some(&i) = self.edges.get(&points) {
                return Ok(Coedge::new(i, false, pcurve));
            }
            if let Some(&i) = self.edges.get(&reversed(&points)) {
                return Ok(Coedge::new(i, true, pcurve));
            }
        } else {
            require(
                points.iter().all(|x| *x == points[0]),
                "Unresolved graph boundary with coincident endpoints",
            )?;
        }
        let i = self.result.edges.len();
        let spatial = curve(
            points
                .iter()
                .map(|p| Ok(self.point(p)?.to_vec()))
                .collect::<Result<_>>()?,
        );
        self.result.0.edges.push(Edge {
            curve: spatial,
            vertices: ends,
            degenerate: collapsed,
        });
        if !collapsed {
            self.edges.insert(points, i);
        }
        Ok(Coedge::new(i, false, pcurve))
    }
    fn push(&mut self, surface: Surface, coedges: Vec<Coedge>, reversed: bool) {
        let outer = self.result.loops.len();
        let face = self.result.faces.len();
        self.result.0.loops.push(Loop { coedges });
        self.result.0.faces.push(Face {
            surface,
            outer,
            holes: vec![],
        });
        self.uses.push(FaceUse { face, reversed });
    }
    fn cap_wire(&mut self, polygon: &Polygon, graph: &Graph<'_>) -> Result<Vec<Coedge>> {
        let mut coedges = Vec::with_capacity(polygon.len());
        for i in 0..polygon.len() {
            let k = if graph.negative() {
                polygon.len() - i - 1
            } else {
                i
            };
            let mut a = &polygon[k];
            let mut b = &polygon[(k + 1) % polygon.len()];
            if graph.negative() {
                std::mem::swap(&mut a, &mut b);
            }
            coedges.push(self.edge(self.arc(graph, a, b), graph.uv(a)?, graph.uv(b)?)?);
        }
        Ok(coedges)
    }
    fn cap(&mut self, polygon: &Polygon, graph: &Graph<'_>, bottom: bool) -> Result<()> {
        let coedges = self.cap_wire(polygon, graph)?;
        self.push(
            graph.support.source().clone(),
            coedges,
            graph.negative() ^ bottom,
        );
        Ok(())
    }
    fn wall(&mut self, low: Arc, high: Arc) -> Result<()> {
        if low == high {
            return Ok(());
        }
        let mut controls = Vec::new();
        let mut positive = false;
        for (lo, hi) in low.iter().zip(&high) {
            let a = self.point(lo)?;
            let b = self.point(hi)?;
            require(
                a[0..2] == b[0..2] && a[2] <= b[2],
                "Ruled graph boundary crosses its opposite edge",
            )?;
            positive |= a[2] < b[2];
            controls.push(vec![a.to_vec(), b.to_vec()]);
        }
        require(positive, "Positive wall thickness was lost in storage")?;
        let surface = Surface {
            degree_u: 4,
            degree_v: 1,
            knots_u: [vec![0.; 5], vec![1.; 5]].concat(),
            knots_v: vec![0., 0., 1., 1.],
            control_points: controls,
            weights: vec![vec![1.; 2]; 5],
            periodic_u: false,
            periodic_v: false,
        };
        let left = vec![high[0].clone(), low[0].clone()];
        let right = vec![low[4].clone(), high[4].clone()];
        let uses = vec![
            self.edge(low, [0., 0.], [1., 0.])?,
            self.edge(right, [1., 0.], [1., 1.])?,
            self.edge(reversed(&high), [1., 1.], [0., 1.])?,
            self.edge(left, [0., 1.], [0., 0.])?,
        ];
        self.push(surface, uses, false);
        Ok(())
    }
    pub(super) fn separated(&mut self, graphs: &[Graph<'_>; 2], upper: usize) -> Result<()> {
        let high = &graphs[upper];
        let low = &graphs[1 - upper];
        let square = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|p| p.map(number));
        let mut vertices = vec![];
        // Positivity on a whole side need not imply positive Bernstein
        // coefficients. Subdivide only the sides whose hulls overlap.
        for (a, b) in square.iter().zip(square.iter().cycle().skip(1)) {
            let mut pending = vec![(a.clone(), b.clone())];
            while let Some((start, end)) = pending.pop() {
                require(
                    vertices.len() + pending.len() < 128,
                    "Slab rim refinement limit reached",
                )?;
                let top = heights(&high.poly, &start, &end);
                let base = heights(&low.poly, &start, &end);
                if top.iter().zip(&base).all(|(t, b)| t > b) {
                    vertices.push(start);
                } else {
                    let mid: Point = std::array::from_fn(|k| (&start[k] + &end[k]) / number(2));
                    pending.push((mid.clone(), end));
                    pending.push((start, mid));
                }
            }
        }
        for (i, g) in graphs.iter().enumerate() {
            self.cap(&vertices, g, i != upper)?;
        }
        for (a, b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            self.wall(self.arc(low, a, b), self.arc(high, a, b))?;
        }
        Ok(())
    }

    pub fn add(
        &mut self,
        poly: &Polygon,
        upper: &Graph<'_>,
        lower: &Graph<'_>,
        difference: bool,
    ) -> Result<()> {
        self.cap(poly, upper, false)?;
        self.cap(poly, lower, true)?;
        for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
            if rim(a, b) {
                self.wall(self.arc(lower, a, b), self.arc(upper, a, b))?;
            } else if difference {
                require(
                    self.arc(lower, a, b) == self.arc(upper, a, b),
                    "The two graphs do not agree along an internal cut",
                )?;
            }
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Model> {
        self.result.0.shells.push(Shell {
            closed: true,
            faces: self.uses,
        });
        self.result.0.bodies.push(Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        self.result.rebuild_topology_ids();
        self.result.validate()?;
        Ok(self.result)
    }
}
