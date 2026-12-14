//! Explicit exchange approximation of an admitted rational extrusion.
//! The exact model remains authoritative. No proof of material inclusion or
//! exact tangency is transferred to the binary64 copy.
use super::*;
use crate::feature_ops::AdmittedFullRound;
use crate::{Model, TopologyIds};
use num_traits::ToPrimitive;
use nurbs_core::surface::Surface as FloatSurface;

fn rounded(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| refused("Rational exchange coordinate exceeds binary64"))
}
fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| refused("Non-finite exchange coordinate"))
}
fn knots(degree: usize, lo: f64, hi: f64) -> Vec<f64> {
    [vec![lo; degree + 1], vec![hi; degree + 1]].concat()
}

/// For normalized Bernstein factors the controls form a convex combination.
/// If relative weight errors are bounded by e<1, the change in that weighted
/// mean is at most 2*max_norm*e/(1-e). Include the largest positional error.
/// All residuals are computed over Q, including the actual rounded weights.
#[derive(Default)]
struct Rounding {
    displacement: Q,
    relative: Q,
    magnitude: Q,
}
impl Rounding {
    fn control(&mut self, numerator: &[Q], denominator: &Q) -> Result<(Vec<f64>, f64)> {
        let w = rounded(denominator)?;
        if w <= 0. || denominator <= &Q::zero() {
            return Err(refused("Exchange lost a positive rational weight"));
        }
        let e = (q(w)? - denominator).abs() / denominator;
        if e > self.relative {
            self.relative = e;
        }
        let mut displacement = Q::zero();
        let mut magnitude = Q::zero();
        let mut cp = Vec::with_capacity(numerator.len());
        for x in numerator {
            let exact = x / denominator;
            let actual = rounded(&exact)?;
            displacement += (q(actual)? - &exact).abs();
            magnitude += exact.abs();
            cp.push(actual);
        }
        if displacement > self.displacement {
            self.displacement = displacement;
        }
        if magnitude > self.magnitude {
            self.magnitude = magnitude;
        }
        Ok((cp, w))
    }
    fn upper(self) -> Result<Q> {
        if self.relative >= Q::one() {
            return Err(refused("Exchange rational weights are ill-conditioned"));
        }
        Ok(self.displacement
            + (&self.magnitude + &self.magnitude) * &self.relative / (Q::one() - &self.relative))
    }
}

fn curve<const N: usize>(net: &[[Q; N]], bound: &mut Rounding) -> Result<Curve> {
    let degree = net
        .len()
        .checked_sub(1)
        .ok_or_else(|| refused("Empty exact curve"))?;
    let mut weights = Vec::new();
    let mut control_points = Vec::new();
    for point in net {
        let (p, w) = bound.control(&point[..N - 1], &point[N - 1])?;
        control_points.push(p);
        weights.push(w);
    }
    Ok(Curve {
        degree,
        control_points,
        weights,
        knots: knots(degree, 0., 1.),
        periodic: false,
    })
}

fn surface(s: &Surface, bound: &mut Rounding) -> Result<FloatSurface> {
    let net = s.controls();
    let [lo, hi] = s.bounds();
    let degree_u = net.len() - 1;
    let degree_v = net[0].len() - 1;
    let mut control_points = Vec::new();
    let mut weights = Vec::new();
    for row in net {
        let mut coords = Vec::new();
        let mut wts = Vec::new();
        for point in row {
            let (p, w) = bound.control(&point[..3], &point[3])?;
            coords.push(p);
            wts.push(w);
        }
        control_points.push(coords);
        weights.push(wts);
    }
    Ok(FloatSurface {
        degree_u,
        degree_v,
        control_points,
        weights,
        knots_u: knots(degree_u, rounded(&lo[0])?, rounded(&hi[0])?),
        knots_v: knots(degree_v, rounded(&lo[1])?, rounded(&hi[1])?),
        periodic_u: false,
        periodic_v: false,
    })
}

impl AdmittedFullRound {
    /// Exchange-only copy retaining the admitted patch and coedge graph.
    /// The second result bounds the deviation of 3D curves and untrimmed
    /// supports at corresponding normalized parameters, in millimetres.
    /// Trim lifts receive a separate whole-interval check on the rounded model.
    pub fn exchange_model(&self, max_cells: usize) -> Result<(Model, f64)> {
        let m = self.model();
        let mut xyz = Rounding::default();
        let mut vertices = Vec::new();
        for v in &m.vertices {
            let (p, _) = xyz.control(&v.point, &Q::one())?;
            vertices.push(Vertex {
                point: [p[0], p[1], p[2]],
            });
        }
        let mut edges = Vec::new();
        for e in &m.edges {
            edges.push(Edge {
                curve: curve(&e.curve.net, &mut xyz)?,
                vertices: e.vertices,
                degenerate: e.degenerate,
            });
        }
        let mut loops = Vec::new();
        for wire in &m.loops {
            let mut coedges = Vec::new();
            for c in &wire.coedges {
                if c.trim().is_some() {
                    return Err(refused("Unexpected partial use in exact extrusion"));
                }
                let pc = curve(&c.pcurve.net, &mut Rounding::default())?;
                coedges.push(Coedge::new(c.edge, c.reversed, pc));
            }
            loops.push(Loop { coedges });
        }
        let mut faces = Vec::new();
        for f in &m.faces {
            faces.push(Face {
                surface: surface(&f.surface, &mut xyz)?,
                outer: f.outer,
                holes: f.holes.clone(),
            });
        }
        let bound = xyz.upper()?;
        let approx = rounded(&bound)?;
        let upper = if q(approx)? < bound {
            approx.next_up()
        } else {
            approx
        };
        if upper > m.tolerance_mm / 4. {
            return Err(refused(
                "Rational exchange error exceeds one quarter of the model tolerance",
            ));
        }
        let lineage = self.lineage()?;
        let ids = lineage.identities;
        let result = Model(
            brep_topology::Model {
                vertices,
                edges,
                loops,
                faces,
                shells: m.shells.clone(),
                bodies: m.bodies.clone(),
                tolerance_mm: m.tolerance_mm,
            },
            TopologyIds {
                vertices: ids.vertices,
                edges: ids.edges,
                loops: ids.loops,
                faces: ids.faces,
                shells: ids.shells,
                bodies: ids.bodies,
                change_set: lineage.change_set,
                ..TopologyIds::default()
            },
        );
        result.validate_continuous(max_cells)?;
        Ok((result, upper))
    }
}
