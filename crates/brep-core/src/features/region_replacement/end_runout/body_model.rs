//! Materialize the axial seven-face shell in the editor's shared-edge model.
use super::{CappedRunoutShell, refused};
use crate::{Body, Coedge, Curve, Edge, Face, FaceUse, Loop, Model, Shell, Surface, Vertex};
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::Result;

fn finite(q: &Q) -> Result<f64> {
    q.to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| refused("Unrepresentable body coordinate"))
}

fn edge_curve(h: Vec<[Q; 4]>) -> Result<Curve> {
    let n = h.len();
    let curve = Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: h
            .iter()
            .map(|p| (0..3).map(|k| finite(&(&p[k] / &p[3]))).collect())
            .collect::<Result<_>>()?,
        weights: h.iter().map(|p| finite(&p[3])).collect::<Result<_>>()?,
        periodic: false,
    };
    curve.validate()?;
    Ok(curve)
}

impl CappedRunoutShell<'_> {
    /// Build physical YZ cap charts and preserve all fifteen edge identities.
    pub fn axial_body_model(&self, tolerance_mm: f64) -> Result<Model> {
        if !(tolerance_mm.is_finite() && tolerance_mm > 0.)
            || !self.cap_contacts_only_at_registered_edges()
            || !self.side_contacts_only_at_registered_edges(100_000)?
        {
            return Err(refused(
                "Require an embedded axial shell and positive tolerance",
            ));
        }
        let model = brep_topology::Model {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm,
        };
        let mut m = Model(model, Default::default());
        for i in 0..15 {
            let curve = edge_curve(self.spatial_edge_controls(i)?)?;
            let vertices = if i < 10 {
                m.vertices.push(Vertex {
                    point: std::array::from_fn(|k| curve.control_points[0][k]),
                });
                [i, i / 5 * 5 + (i + 1) % 5]
            } else {
                [i - 10, i - 5]
            };
            m.edges.push(Edge {
                vertices,
                curve,
                degenerate: false,
            });
        }
        let r = self.caps()[0].runout();
        let panel = &r.panels()[0];
        let face = &panel.faces[0];
        let pc = &panel.loops[face.outer].coedges[0].pcurve;
        let sides = [
            &face.surface,
            &r.supports[1],
            &self.walls()[0],
            &self.walls()[1],
            &r.supports[0],
        ];
        let mut uses = Vec::new();
        let mut reverse_shell = false;
        for (i, edges) in self.faces().iter().enumerate() {
            let (surface, mut coedges) = if i < 5 {
                let s = sides[i];
                let [u, w] = if i == 0 {
                    [pc.control_points[0][0], pc.control_points[1][0]]
                } else {
                    r.traces[0].along
                };
                let mut v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
                if i == 1 {
                    v[0] = r.traces[1].at;
                }
                if i == 4 {
                    v[1] = r.traces[0].at;
                }
                let uv = [[u, v[1]], [u, v[0]], [w, v[0]], [w, v[1]]];
                let wire = edges
                    .iter()
                    .enumerate()
                    .map(|(j, &(e, rev))| {
                        Ok(Coedge::new(
                            e,
                            rev,
                            Curve::from_polyline(vec![uv[j].to_vec(), uv[(j + 1) % 4].to_vec()])?,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                (s.clone(), wire)
            } else {
                let plane = self.caps()[i - 5].plane();
                if !plane[1].is_zero() || !plane[2].is_zero() || plane[0].is_zero() {
                    return Err(refused("Body export requires axial caps"));
                }
                let x = finite(&(-&plane[3] / &plane[0]))?;
                let mut wire = Vec::new();
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for &(e, rev) in edges {
                    let mut c = m.edges[e].curve.clone();
                    for p in &mut c.control_points {
                        p.remove(0);
                        for k in 0..2 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                    wire.push(Coedge::new(e, rev, if rev { c.reverse()? } else { c }));
                }
                let [a, b] = lo;
                let [c, d] = hi;
                let s = Surface {
                    degree_u: 1,
                    degree_v: 1,
                    knots_u: vec![a, a, c, c],
                    knots_v: vec![b, b, d, d],
                    control_points: [a, c]
                        .map(|y| [b, d].map(|z| vec![x, y, z]).to_vec())
                        .to_vec(),
                    weights: vec![vec![1.; 2]; 2],
                    periodic_u: false,
                    periodic_v: false,
                };
                (s, wire)
            };
            let area: f64 = coedges
                .iter()
                .map(|e| {
                    let p = &e.pcurve.control_points;
                    let a = &p[0];
                    let b = p.last().ok_or_else(|| refused("Empty face pcurve"))?;
                    Ok(a[0] * b[1] - a[1] * b[0])
                })
                .sum::<Result<f64>>()?;
            if !area.is_finite() || area == 0. {
                return Err(refused("Indeterminate face orientation"));
            }
            let reversed = area < 0.;
            if reversed {
                coedges.reverse();
                for e in &mut coedges {
                    e.reversed = !e.reversed;
                    e.pcurve = e.pcurve.reverse()?;
                }
            }
            if i == 5 {
                reverse_shell = !reversed;
            }
            m.loops.push(Loop { coedges });
            m.faces.push(Face {
                surface,
                outer: i,
                holes: vec![],
            });
            uses.push(FaceUse { face: i, reversed });
        }
        for f in &mut uses {
            f.reversed ^= reverse_shell;
        }
        m.shells.push(Shell {
            faces: uses,
            closed: true,
        });
        m.bodies.push(Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        m.rebuild_topology_ids();
        m.validate()?;
        let closure = crate::watertight::inspect_with_exact(&m, 100_000, 1_000_000)?;
        if closure.closure.status != crate::watertight::Closure::WithinTolerance {
            return Err(refused(
                "Materialized axial shell failed continuous edge agreement",
            ));
        }
        Ok(m)
    }
}
